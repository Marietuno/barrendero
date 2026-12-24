// Acceso directo a discos y volúmenes (\\.\PhysicalDriveN, \\.\X:).
// Windows exige que en este modo las posiciones, los tamaños y la memoria estén alineados al sector.
use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};
use std::fs::{File, OpenOptions};
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::System::IO::DeviceIoControl;

pub const ALIGN: usize = 4096;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;

pub fn round_up(v: u64, a: u64) -> u64 {
    v.div_ceil(a) * a
}

/// Memoria alineada a 4 KB (necesaria para leer/escribir sin caché).
pub struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
    layout: Layout,
}

unsafe impl Send for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize) -> Self {
        let len = (round_up(len.max(ALIGN) as u64, ALIGN as u64)) as usize;
        let layout = Layout::from_size_align(len, ALIGN).expect("tamaño de búfer");
        let ptr = unsafe { alloc_zeroed(layout) };
        if ptr.is_null() {
            handle_alloc_error(layout);
        }
        Self { ptr, len, layout }
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr, self.layout) }
    }
}

pub struct RawDevice {
    f: File,
    pub len: u64,
}

fn device_length(f: &File) -> Option<u64> {
    let mut out: i64 = 0;
    let mut ret: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle() as _,
            IOCTL_DISK_GET_LENGTH_INFO,
            std::ptr::null(),
            0,
            &mut out as *mut i64 as *mut _,
            8,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && out > 0).then_some(out as u64)
}

pub fn friendly_err(e: &io::Error) -> String {
    if e.kind() == io::ErrorKind::PermissionDenied {
        "acceso denegado: abre Barrendero como administrador".into()
    } else {
        e.to_string()
    }
}

impl RawDevice {
    /// Abre un disco o volumen. `path` como \\.\PhysicalDrive1 o \\.\E:
    pub fn open(path: &str, write: bool) -> io::Result<Self> {
        let mut o = OpenOptions::new();
        o.read(true);
        if write {
            o.write(true);
        }
        o.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        o.custom_flags(FILE_FLAG_NO_BUFFERING | if write { FILE_FLAG_WRITE_THROUGH } else { 0 });
        let f = o.open(path)?;
        let len = device_length(&f).unwrap_or(0);
        Ok(Self { f, len })
    }

    pub fn volume(letter: char, write: bool) -> io::Result<Self> {
        Self::open(&format!(r"\\.\{}:", letter.to_ascii_uppercase()), write)
    }

    pub fn physical(n: u32, write: bool) -> io::Result<Self> {
        Self::open(&format!(r"\\.\PhysicalDrive{}", n), write)
    }

    /// Lee exactamente buf.len() bytes (posición y tamaño alineados al sector).
    pub fn read_exact_at(&self, buf: &mut [u8], mut off: u64) -> io::Result<()> {
        let mut done = 0;
        while done < buf.len() {
            let n = self.f.seek_read(&mut buf[done..], off)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "fin del dispositivo"));
            }
            done += n;
            off += n as u64;
        }
        Ok(())
    }

    pub fn write_all_at(&self, buf: &[u8], mut off: u64) -> io::Result<()> {
        let mut done = 0;
        while done < buf.len() {
            let n = self.f.seek_write(&buf[done..], off)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "no se pudo escribir"));
            }
            done += n;
            off += n as u64;
        }
        Ok(())
    }

    /// Lee un rango cualquiera (sin alinear): se encarga de alinear por dentro.
    pub fn read_bytes(&self, off: u64, len: usize) -> io::Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let a = ALIGN as u64;
        let start = off / a * a;
        let mut end = round_up(off + len as u64, a);
        if self.len > 0 && end > self.len {
            end = self.len;
        }
        if end <= off {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "fuera del dispositivo"));
        }
        let total = (end - start) as usize;
        let mut b = AlignedBuf::new(total);
        self.read_exact_at(&mut b[..total], start)?;
        let s = (off - start) as usize;
        let e = (s + len).min(total);
        Ok(b[s..e].to_vec())
    }

    /// Lee un trozo; si falla, lo lee sector a sector y rellena con ceros los sectores dañados.
    /// Devuelve cuántos sectores no se pudieron leer.
    pub fn read_salvage(&self, buf: &mut [u8], off: u64, sector: usize) -> u64 {
        if self.read_exact_at(buf, off).is_ok() {
            return 0;
        }
        let mut bad = 0;
        let sector = sector.max(512);
        let mut s = 0;
        while s < buf.len() {
            let e = (s + sector).min(buf.len());
            if self.read_exact_at(&mut buf[s..e], off + s as u64).is_err() {
                buf[s..e].fill(0);
                bad += 1;
            }
            s = e;
        }
        bad
    }
}
