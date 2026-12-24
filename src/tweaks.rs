// Anuncios y sugerencias de Windows: se desactivan escribiendo valores en HKCU y se
// restauran borrando esos valores (Windows vuelve a su comportamiento por defecto).
use winreg::enums::*;
use winreg::RegKey;

pub struct Tweak {
    pub name: &'static str,
    pub desc: &'static str,
    /// (clave bajo HKCU, valor, dato que desactiva la publicidad)
    pub values: &'static [(&'static str, &'static str, u32)],
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

pub const TWEAKS: &[Tweak] = &[
    Tweak {
        name: "Sugerencias en el menú Inicio",
        desc: "Aplicaciones «recomendadas» y promociones en el menú Inicio.",
        values: &[(CDM, "SubscribedContent-338388Enabled", 0), (CDM, "SystemPaneSuggestionsEnabled", 0), (ADV, "Start_IrisRecommendations", 0)],
    },
    Tweak {
        name: "Anuncios en la pantalla de bloqueo",
        desc: "Datos curiosos, consejos y promociones sobre la imagen de la pantalla de bloqueo.",
        values: &[(CDM, "RotatingLockScreenOverlayEnabled", 0), (CDM, "SubscribedContent-338387Enabled", 0)],
    },
    Tweak {
        name: "Consejos y sugerencias de Windows",
        desc: "Notificaciones con «trucos» y sugerencias mientras usas Windows.",
        values: &[(CDM, "SubscribedContent-338389Enabled", 0), (CDM, "SoftLandingEnabled", 0)],
    },
    Tweak {
        name: "Contenido sugerido en Configuración",
        desc: "Promociones y sugerencias dentro de la app Configuración.",
        values: &[(CDM, "SubscribedContent-338393Enabled", 0), (CDM, "SubscribedContent-353694Enabled", 0), (CDM, "SubscribedContent-353696Enabled", 0)],
    },
    Tweak {
        name: "Instalación automática de apps sugeridas",
        desc: "Evita que Windows instale juegos y apps patrocinadas por su cuenta.",
        values: &[(CDM, "SilentInstalledAppsEnabled", 0), (CDM, "OemPreInstalledAppsEnabled", 0), (CDM, "PreInstalledAppsEnabled", 0)],
    },
    Tweak {
        name: "«Terminemos de configurar» tras actualizar",
        desc: "Pantallas que insisten en usar OneDrive, Microsoft 365, etc. después de las actualizaciones.",
        values: &[(CDM, "SubscribedContent-310093Enabled", 0), (r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0)],
    },
    Tweak {
        name: "Identificador de publicidad",
        desc: "ID que las apps usan para mostrarte anuncios personalizados.",
        values: &[(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0)],
    },
    Tweak {
        name: "Experiencias personalizadas",
        desc: "Consejos y anuncios basados en tus datos de diagnóstico.",
        values: &[(r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0)],
    },
    Tweak {
        name: "Publicidad en el Explorador de archivos",
        desc: "Avisos promocionales de OneDrive y Microsoft 365 en el Explorador.",
        values: &[(ADV, "ShowSyncProviderNotifications", 0)],
    },
    Tweak {
        name: "Resultados de Bing en la búsqueda de Inicio",
        desc: "Que al buscar en Inicio solo salgan tus apps y archivos, no la web. Se aplica al reiniciar el Explorador.",
        values: &[(r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1)],
    },
];

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

/// true si la publicidad de este apartado ya está desactivada.
pub fn is_blocked(t: &Tweak) -> bool {
    t.values.iter().all(|(k, v, off)| {
        hkcu().open_subkey(k).and_then(|k| k.get_value::<u32, _>(v)).map(|d| d == *off).unwrap_or(false)
    })
}

pub fn block(t: &Tweak) -> Result<(), String> {
    for (k, v, off) in t.values {
        let (key, _) = hkcu().create_subkey(k).map_err(|e| e.to_string())?;
        key.set_value(v, off).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn restore(t: &Tweak) -> Result<(), String> {
    for (k, v, _) in t.values {
        if let Ok(key) = hkcu().open_subkey_with_flags(k, KEY_SET_VALUE) {
            let _ = key.delete_value(v);
        }
    }
    Ok(())
}
