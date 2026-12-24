// Trabajos en segundo plano con progreso y cancelación, para no congelar la ventana.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Ctl {
    progress: Mutex<(String, f32)>,
    cancel: AtomicBool,
}

impl Ctl {
    pub fn set(&self, text: impl Into<String>, frac: f32) {
        if let Ok(mut p) = self.progress.lock() {
            *p = (text.into(), frac.clamp(0.0, 1.0));
        }
    }
    pub fn text(&self, text: impl Into<String>) {
        if let Ok(mut p) = self.progress.lock() {
            p.0 = text.into();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

pub struct Job<T> {
    ctl: Arc<Ctl>,
    result: Arc<Mutex<Option<Result<T, String>>>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn<F>(ctx: &eframe::egui::Context, f: F) -> Self
    where
        F: FnOnce(&Ctl) -> T + Send + 'static,
    {
        let ctl = Arc::new(Ctl::default());
        let result = Arc::new(Mutex::new(None));
        let (c, r, ctx) = (ctl.clone(), result.clone(), ctx.clone());
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&c)));
            let out = out.map_err(|e| {
                e.downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| e.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "error interno".into())
            });
            if let Ok(mut g) = r.lock() {
                *g = Some(out);
            }
            ctx.request_repaint();
        });
        Job { ctl, result }
    }

    /// Devuelve el resultado una sola vez cuando el trabajo ha terminado.
    pub fn poll(&self) -> Option<Result<T, String>> {
        self.result.lock().ok()?.take()
    }

    pub fn progress(&self) -> (String, f32) {
        self.ctl.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.ctl.cancel.store(true, Ordering::Relaxed);
    }
}

/// Comprueba un trabajo opcional: si terminó, lo quita y devuelve su resultado.
pub fn take<T: Send + 'static>(job: &mut Option<Job<T>>) -> Option<Result<T, String>> {
    let r = job.as_ref()?.poll();
    if r.is_some() {
        *job = None;
    }
    r
}
