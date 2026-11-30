use serde::Serialize;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::path::BaseDirectory;
use tauri::{Emitter, Manager};

/// Nombre del script dentro de los recursos de la app (bundle.resources en tauri.conf.json).
const SCRIPT_RESOURCE: &str = "disk-clean";
/// Bash del sistema (3.2): siempre existe y el script se mantiene compatible con él.
const BASH: &str = "/bin/bash";
/// Líneas de stderr que se guardan para el mensaje de error si el script falla.
const STDERR_TAIL_LINES: usize = 5;
/// Evento con cada línea que imprime disk-clean mientras limpia.
/// Debe coincidir con CLEANER_EVENT.LOG en src/shared/services/constants.ts.
pub const LOG_EVENT: &str = "cleaner://log";

// Códigos de error que traduce el frontend (src/features/cleaner/constants.ts).
const ERR_SCRIPT_NOT_FOUND: &str = "script-not-found";
const ERR_SCRIPT_FAILED: &str = "script-failed";
const ERR_INVALID_ITEM: &str = "invalid-item";
const ERR_BUSY: &str = "busy";

/// Un análisis y una limpieza a la vez: borrar mientras se mide daría tamaños falsos.
static BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;

impl BusyGuard {
    fn acquire() -> Result<Self, String> {
        BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| BusyGuard)
            .map_err(|_| ERR_BUSY.to_string())
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// Espejo de `CleanItem` en src/shared/models/cleanItem.ts.
#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CleanItem {
    pub id: String,
    pub section: String,
    /// "rm" | "cmd" | "info" (info = solo se muestra, nunca se limpia).
    pub kind: String,
    /// `None` cuando el script no puede estimar lo que libera (p. ej. `pnpm store prune`).
    pub bytes: Option<u64>,
    pub label: String,
    /// Aviso del script: `None`, "app-bundle" (contiene un .app y se saltará) o "close-app"
    /// (descargas de un actualizador: cerrar esa app antes).
    pub note: Option<String>,
    /// Tope de lo que puede liberar cuando `bytes` es `None` (p. ej. el total del
    /// store antes de `pnpm store prune`); `None` si no hay.
    pub max_bytes: Option<u64>,
    /// Líneas de shell para limpiarlo a mano (`rm -rf …` o el comando); vacío en info.
    pub commands: Vec<String>,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub free_bytes: u64,
    pub items: Vec<CleanItem>,
    /// Informe de `--dry-run` que acompaña a `--list`: lo que se ve en la pestaña Salida.
    pub log: Vec<String>,
}

/// En la app empaquetada el script va en Resources; en `tauri dev` también se copia
/// a target/, así que la misma ruta sirve en ambos casos.
fn script_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resolve(SCRIPT_RESOURCE, BaseDirectory::Resource)
        .ok()
        .filter(|path| path.is_file())
        .ok_or_else(|| ERR_SCRIPT_NOT_FOUND.to_string())
}

/// Salida de `disk-clean --list`: "free\t<bytes>", una línea "item\t…" por elemento
/// y el informe del dry run como líneas "log\t…".
fn parse_list(stdout: &str) -> ScanResult {
    let mut result = ScanResult {
        free_bytes: 0,
        items: Vec::new(),
        log: Vec::new(),
    };
    for line in stdout.lines() {
        // El texto del informe puede llevar tabuladores: no se trocea.
        if let Some(text) = line.strip_prefix("log\t") {
            result.log.push(text.to_string());
            continue;
        }
        // "manual\t<id>\t<línea>": el comando tampoco se trocea; va tras su "item".
        if let Some(rest) = line.strip_prefix("manual\t") {
            if let Some((id, command)) = rest.split_once('\t') {
                if let Some(item) = result.items.iter_mut().rev().find(|item| item.id == id) {
                    item.commands.push(command.to_string());
                }
            }
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["free", bytes] => result.free_bytes = bytes.parse().unwrap_or(0),
            ["item", id, section, kind, bytes, label, rest @ ..] => {
                result.items.push(CleanItem {
                    id: id.to_string(),
                    section: section.to_string(),
                    kind: kind.to_string(),
                    // -1 = tamaño desconocido
                    bytes: bytes
                        .parse::<i64>()
                        .ok()
                        .and_then(|b| u64::try_from(b).ok()),
                    label: label.to_string(),
                    // 7.º campo opcional: un script antiguo no lo imprime.
                    note: rest
                        .first()
                        .filter(|note| !note.is_empty())
                        .map(|note| note.to_string()),
                    // 8.º campo opcional: -1 o ausente = sin tope.
                    max_bytes: rest
                        .get(1)
                        .and_then(|b| b.parse::<i64>().ok())
                        .and_then(|b| u64::try_from(b).ok()),
                    commands: Vec::new(),
                })
            }
            _ => {}
        }
    }
    result
}

/// Los ids viajan a la línea de comandos separados por comas: solo caracteres
/// que el script genera (ver `slug` en cli/disk-clean).
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn scan(app: &tauri::AppHandle) -> Result<ScanResult, String> {
    let _busy = BusyGuard::acquire()?;
    let output = Command::new(BASH)
        .arg(script_path(app)?)
        .arg("--list")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{ERR_SCRIPT_FAILED}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{ERR_SCRIPT_FAILED}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(parse_list(&String::from_utf8_lossy(&output.stdout)))
}

/// Ejecuta `disk-clean --only <ids>` y reenvía cada línea al frontend según sale,
/// para que la limpieza (que puede tardar minutos con docker o brew) no parezca colgada.
pub fn clean(app: &tauri::AppHandle, ids: &[String]) -> Result<(), String> {
    if ids.is_empty() || !ids.iter().all(|id| valid_id(id)) {
        return Err(ERR_INVALID_ITEM.to_string());
    }
    let _busy = BusyGuard::acquire()?;
    let mut child = Command::new(BASH)
        .arg(script_path(app)?)
        .arg("--only")
        .arg(ids.join(","))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{ERR_SCRIPT_FAILED}: {e}"))?;
    // stderr se vacía en su propio hilo: si nadie lo lee, `rm` llena el pipe
    // (p. ej. un "Operation not permitted" por archivo de un .app protegido),
    // se bloquea al escribir y stdout nunca llega a EOF: la limpieza se cuelga.
    let stderr_reader = child.stderr.take().map(|stderr| {
        let app = app.clone();
        std::thread::spawn(move || {
            let mut tail: VecDeque<String> = VecDeque::with_capacity(STDERR_TAIL_LINES);
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = app.emit(LOG_EVENT, &line);
                if tail.len() == STDERR_TAIL_LINES {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
            Vec::from(tail).join("\n")
        })
    });
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = app.emit(LOG_EVENT, line);
        }
    }
    let status = child
        .wait()
        .map_err(|e| format!("{ERR_SCRIPT_FAILED}: {e}"))?;
    let stderr_tail = stderr_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(format!("{ERR_SCRIPT_FAILED}: {}", stderr_tail.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_output() {
        let out = "free\t1000\nitem\tnpm-cache\tpackages\tcmd\t42\tnpm cache clean --force\n\
                   item\tpnpm-prune\tpackages\tcmd\t-1\tpnpm store prune\nnoise\n";
        let result = parse_list(out);
        assert_eq!(result.free_bytes, 1000);
        assert_eq!(result.items.len(), 2);
        assert_eq!(result.items[0].bytes, Some(42));
        assert_eq!(result.items[1].bytes, None);
        assert_eq!(result.items[1].label, "pnpm store prune");
        assert_eq!(result.items[0].note, None);
        assert!(result.log.is_empty());
    }

    #[test]
    fn parses_dry_run_log() {
        let out = "free\t1000\nlog\tFree before: 1G  (dry run)\nlog\t\nlog\t  1M\ta\tb\n";
        let result = parse_list(out);
        assert_eq!(result.items.len(), 0);
        assert_eq!(result.log, vec!["Free before: 1G  (dry run)", "", "  1M\ta\tb"]);
    }

    #[test]
    fn parses_manual_commands() {
        let out = "item\ttrash\ttrash\tcmd\t-1\t~/.Trash\t\n\
                   manual\ttrash\t(cd ~ && osascript -e 'tell app \"Finder\" to empty trash')\n\
                   item\tnm\tnode-modules\trm\t42\t~/a/node_modules\t\n\
                   manual\tnm\trm -rf ~/a/node_modules\n\
                   manual\tnm\trm -rf ~/b\\ c/node_modules\n";
        let result = parse_list(out);
        assert_eq!(
            result.items[0].commands,
            vec!["(cd ~ && osascript -e 'tell app \"Finder\" to empty trash')"]
        );
        assert_eq!(
            result.items[1].commands,
            vec!["rm -rf ~/a/node_modules", "rm -rf ~/b\\ c/node_modules"]
        );
    }

    #[test]
    fn parses_item_notes() {
        let out = "item\tLibrary_Caches_dotslash\tcaches\trm\t42\t~/Library/Caches/dotslash\tapp-bundle\n\
                   item\tnpm-cache\tpackages\tcmd\t42\tnpm cache clean --force\t\n";
        let result = parse_list(out);
        assert_eq!(result.items[0].note.as_deref(), Some("app-bundle"));
        assert_eq!(result.items[1].note, None);
    }

    #[test]
    fn parses_max_bytes() {
        let out = "item\tpnpm-prune\tpackages\tcmd\t-1\tpnpm store prune\t\t2048\n\
                   item\tnpm-cache\tpackages\tcmd\t42\tnpm cache clean --force\t\t-1\n\
                   item\told\tpackages\tcmd\t42\told script\t\n";
        let result = parse_list(out);
        assert_eq!(result.items[0].max_bytes, Some(2048));
        assert_eq!(result.items[1].max_bytes, None);
        assert_eq!(result.items[2].max_bytes, None);
    }

    #[test]
    fn rejects_ids_that_could_break_the_command_line() {
        assert!(valid_id("Library_Caches_net.imput.helium"));
        assert!(valid_id("backups-sito-chat"));
        assert!(!valid_id(""));
        assert!(!valid_id("a,b"));
        assert!(!valid_id("x; rm -rf ~"));
    }
}
