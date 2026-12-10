//! Persistent PaddleOCR PP-OCRv5 subprocess worker client (`ADR-0026`).

use std::borrow::Cow;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const OCR_ENGINE_NAME: &str = "paddleocr-ppocrv5";

const OCR_WORKER_SCRIPT: &str = include_str!("../../scripts/ocr_worker.py");
// Windows ships the launcher as `python.exe`; Linux distributions only guarantee `python3`.
#[cfg(windows)]
const OCR_PYTHON: &str = "python";
#[cfg(not(windows))]
const OCR_PYTHON: &str = "python3";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OcrWorkerBox {
    pub text: String,
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub center: [f32; 2],
    pub score: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OcrWorkerRequest<'a> {
    pub raw_path: &'a Path,
    pub prep_path: Option<&'a Path>,
    pub boxes_path: Option<&'a Path>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OcrWorkerResponse {
    pub engine: String,
    pub provider: String,
    pub boxes: Vec<OcrWorkerBox>,
}

/// Structured Portau recognition result returned by `PaddleOcrWorker::scan_portau`.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct PortauPaddleScan {
    pub detected: bool,
    pub board: [String; 13],
    pub my_hand: [String; 4],
    pub opp_hand: [String; 4],
    pub my_score: Option<i16>,
    pub opp_score: Option<i16>,
    pub my_turn: Option<bool>,
    pub board_slots_xy: [[f32; 2]; 13],
    pub my_hand_xy: [[f32; 2]; 4],
    pub swap_one_xy: [f32; 2],
    pub swap_all_xy: [f32; 2],
}

#[derive(serde::Serialize)]
struct WireRequest<'a> {
    raw_path: Cow<'a, str>,
    prep_path: Option<Cow<'a, str>>,
    boxes_path: Option<Cow<'a, str>>,
}

#[derive(serde::Serialize)]
struct WirePortauRequest<'a> {
    mode: &'static str,
    raw_path: Cow<'a, str>,
    debug_path: Option<Cow<'a, str>>,
}

#[derive(serde::Deserialize)]
struct WireResponse {
    ok: bool,
    engine: String,
    provider: String,
    #[serde(default)]
    boxes: Vec<OcrWorkerBox>,
    #[serde(default)]
    portau: Option<PortauPaddleScan>,
    error: Option<String>,
}

struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct PaddleOcrWorker {
    program: String,
    args: Vec<String>,
    process: Mutex<Option<WorkerProcess>>,
}

fn materialize_worker_script() -> Result<std::path::PathBuf, String> {
    let path = std::env::temp_dir().join("wf_bot_ocr_worker.py");
    let needs_write = std::fs::read_to_string(&path)
        .map(|existing| existing != OCR_WORKER_SCRIPT)
        .unwrap_or(true);
    if needs_write {
        std::fs::write(&path, OCR_WORKER_SCRIPT)
            .map_err(|e| format!("write embedded ocr_worker.py to {}: {e}", path.display()))?;
    }
    Ok(path)
}

impl PaddleOcrWorker {
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<PaddleOcrWorker> = OnceLock::new();
        GLOBAL.get_or_init(|| {
            // Materialize the embedded Python script to a temp file so Windows CreateProcess
            // never hits the 32,767-char command-line limit (os error 206).
            let script_arg = materialize_worker_script()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "apps/wf-bot/scripts/ocr_worker.py".to_owned());
            Self::with_command(OCR_PYTHON, vec!["-u".to_owned(), script_arg])
        })
    }

    pub fn with_command(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            process: Mutex::new(None),
        }
    }

    fn spawn(&self) -> Result<WorkerProcess, String> {
        // Re-materialize if an OS temp cleaner removed the script between restarts.
        if self.args.len() == 2 && self.args[0] == "-u" && !Path::new(&self.args[1]).is_file() {
            let _ = materialize_worker_script();
        }
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("ocr worker spawn '{}': {e}", self.program))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "ocr worker missing stdin pipe".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "ocr worker missing stdout pipe".to_owned())?;
        Ok(WorkerProcess {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    fn exchange(proc: &mut WorkerProcess, payload: &str) -> Result<String, String> {
        proc.stdin
            .write_all(payload.as_bytes())
            .and_then(|()| proc.stdin.flush())
            .map_err(|e| format!("ocr worker write failed: {e}"))?;

        let mut line = String::new();
        let n = proc
            .stdout
            .read_line(&mut line)
            .map_err(|e| format!("ocr worker read failed: {e}"))?;
        if n == 0 {
            return Err("ocr worker closed stdout unexpectedly".to_owned());
        }
        Ok(line)
    }

    /// Pre-spawns the persistent worker so Python/ONNX/CUDA init completes before the first OCR call.
    pub fn warmup(&self) {
        let mut guard = self.process.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            match self.spawn() {
                Ok(proc) => *guard = Some(proc),
                Err(e) => eprintln!("[wf-bot] ocr worker warmup failed: {e}"),
            }
        }
    }

    pub fn scan(&self, req: &OcrWorkerRequest<'_>) -> Result<OcrWorkerResponse, String> {
        let wire_req = WireRequest {
            raw_path: req.raw_path.to_string_lossy(),
            prep_path: req.prep_path.map(Path::to_string_lossy),
            boxes_path: req.boxes_path.map(Path::to_string_lossy),
        };
        let mut payload = serde_json::to_string(&wire_req)
            .map_err(|e| format!("ocr worker serialize request: {e}"))?;
        payload.push('\n');

        let mut guard = self.process.lock().unwrap_or_else(|e| e.into_inner());
        let mut line = None;
        for attempt in 0..2 {
            if guard.is_none() {
                *guard = Some(self.spawn()?);
            }
            let proc = guard.as_mut().expect("worker process initialized");
            match Self::exchange(proc, &payload) {
                Ok(resp_line) => {
                    line = Some(resp_line);
                    break;
                }
                Err(err) => {
                    *guard = None;
                    if attempt == 1 {
                        return Err(err);
                    }
                }
            }
        }
        let line = line.expect("loop exits with line or early Err");

        let resp: WireResponse = serde_json::from_str(line.trim_end()).map_err(|e| {
            *guard = None;
            format!("ocr worker invalid json: {e}")
        })?;
        if resp.ok {
            Ok(OcrWorkerResponse {
                engine: resp.engine,
                provider: resp.provider,
                boxes: resp.boxes,
            })
        } else {
            Err(resp
                .error
                .unwrap_or_else(|| "ocr worker returned error without message".to_owned()))
        }
    }

    /// Runs the dedicated PaddleOCR PP-OCRv5 (`ESLAV` + `EN`) Portau table & card recognizer.
    pub fn scan_portau(
        &self,
        raw_path: &Path,
        debug_path: Option<&Path>,
    ) -> Result<PortauPaddleScan, String> {
        let wire_req = WirePortauRequest {
            mode: "portau",
            raw_path: raw_path.to_string_lossy(),
            debug_path: debug_path.map(Path::to_string_lossy),
        };
        let mut payload = serde_json::to_string(&wire_req)
            .map_err(|e| format!("ocr worker serialize portau request: {e}"))?;
        payload.push('\n');

        let mut guard = self.process.lock().unwrap_or_else(|e| e.into_inner());
        let mut line = None;
        for attempt in 0..2 {
            if guard.is_none() {
                *guard = Some(self.spawn()?);
            }
            let proc = guard.as_mut().expect("worker process initialized");
            match Self::exchange(proc, &payload) {
                Ok(resp_line) => {
                    line = Some(resp_line);
                    break;
                }
                Err(err) => {
                    *guard = None;
                    if attempt == 1 {
                        return Err(err);
                    }
                }
            }
        }
        let line = line.expect("loop exits with line or early Err");

        let resp: WireResponse = serde_json::from_str(line.trim_end()).map_err(|e| {
            *guard = None;
            format!("ocr worker invalid portau json: {e}")
        })?;
        if resp.ok {
            resp.portau
                .ok_or_else(|| "ocr worker returned ok without portau payload".to_owned())
        } else {
            Err(resp
                .error
                .unwrap_or_else(|| "ocr worker returned error without message".to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_python_is_the_platform_interpreter() {
        let expected = if cfg!(windows) { "python" } else { "python3" };
        assert_eq!(OCR_PYTHON, expected);
    }

    #[test]
    fn materialize_worker_script_keeps_cli_args_short_for_windows_create_process() {
        let path = materialize_worker_script().expect("materialize embedded ocr_worker.py");
        assert!(path.is_file());
        assert!(path.to_string_lossy().len() < 1024);
        assert_eq!(
            std::fs::read_to_string(&path).expect("read materialized script"),
            OCR_WORKER_SCRIPT
        );
    }

    #[test]
    fn scan_round_trips_jsonl_and_utf8_cyrillic_boxes() {
        let script = r#"
import json, sys
for line in sys.stdin:
    req = json.loads(line)
    resp = {
        "ok": True,
        "engine": "paddleocr-ppocrv5",
        "provider": "CUDAExecutionProvider",
        "boxes": [
            {
                "text": "БЕЗДНА",
                "min_x": 0.1,
                "min_y": 0.2,
                "max_x": 0.3,
                "max_y": 0.4,
                "center": [0.2, 0.3],
                "score": 0.985,
            },
            {
                "text": req["raw_path"] + "|" + str(req["prep_path"]) + "|" + str(req["boxes_path"]),
                "min_x": 0.5,
                "min_y": 0.6,
                "max_x": 0.7,
                "max_y": 0.8,
                "center": [0.6, 0.7],
                "score": 0.91,
            },
        ],
        "error": None,
    }
    sys.stdout.write(json.dumps(resp, ensure_ascii=False) + "\n")
    sys.stdout.flush()
"#;
        let worker = PaddleOcrWorker::with_command(
            OCR_PYTHON,
            vec!["-u".into(), "-c".into(), script.into()],
        );
        let req = OcrWorkerRequest {
            raw_path: Path::new("C:/tmp/sample_raw.png"),
            prep_path: Some(Path::new("C:/tmp/sample_prep.png")),
            boxes_path: Some(Path::new("C:/tmp/sample_boxes.png")),
        };

        let resp = worker.scan(&req).expect("expected ok response");
        assert_eq!(resp.engine, OCR_ENGINE_NAME);
        assert_eq!(resp.provider, "CUDAExecutionProvider");
        assert_eq!(resp.boxes.len(), 2);
        assert_eq!(resp.boxes[0].text, "БЕЗДНА");
        assert_eq!(resp.boxes[0].center, [0.2, 0.3]);
        assert!((resp.boxes[0].score - 0.985).abs() < 1e-5);
        assert_eq!(
            resp.boxes[1].text,
            "C:/tmp/sample_raw.png|C:/tmp/sample_prep.png|C:/tmp/sample_boxes.png"
        );
    }

    #[test]
    fn scan_returns_worker_error_and_reuses_persistent_process() {
        let script = r#"
import json, os, sys
pid = str(os.getpid())
for line in sys.stdin:
    req = json.loads(line)
    if req["raw_path"].endswith("bad.png"):
        resp = {
            "ok": False,
            "engine": "paddleocr-ppocrv5",
            "provider": "CPUExecutionProvider",
            "boxes": [],
            "error": "raw_path not found: bad.png",
        }
    else:
        resp = {
            "ok": True,
            "engine": "paddleocr-ppocrv5",
            "provider": "CPUExecutionProvider",
            "boxes": [{
                "text": pid,
                "min_x": 0.0, "min_y": 0.0, "max_x": 0.1, "max_y": 0.1,
                "center": [0.05, 0.05], "score": 1.0,
            }],
            "error": None,
        }
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#;
        let worker = PaddleOcrWorker::with_command(
            OCR_PYTHON,
            vec!["-u".into(), "-c".into(), script.into()],
        );

        let first = worker
            .scan(&OcrWorkerRequest {
                raw_path: Path::new("ok1.png"),
                prep_path: None,
                boxes_path: None,
            })
            .expect("first ok");
        let err = worker
            .scan(&OcrWorkerRequest {
                raw_path: Path::new("bad.png"),
                prep_path: None,
                boxes_path: None,
            })
            .expect_err("expected error response");
        assert!(err.contains("raw_path not found: bad.png"), "got: {err}");

        let second = worker
            .scan(&OcrWorkerRequest {
                raw_path: Path::new("ok2.png"),
                prep_path: None,
                boxes_path: None,
            })
            .expect("second ok after error");
        assert_eq!(
            first.boxes[0].text, second.boxes[0].text,
            "worker should stay persistent across error responses"
        );
    }

    #[test]
    fn scan_restarts_once_after_unexpected_eof_and_recovers() {
        let sentinel = std::env::temp_dir().join(format!(
            "wf_ocr_restart_test_{}.flag",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&sentinel);

        let script = format!(
            r#"
import json, pathlib, sys
flag = pathlib.Path({:?})
for line in sys.stdin:
    req = json.loads(line)
    if not flag.exists():
        flag.write_text("crashed-once", encoding="utf-8")
        sys.exit(1)
    resp = {{
        "ok": True,
        "engine": "paddleocr-ppocrv5",
        "provider": "DmlExecutionProvider",
        "boxes": [{{
            "text": "UKKO",
            "min_x": 0.2, "min_y": 0.3, "max_x": 0.4, "max_y": 0.5,
            "center": [0.3, 0.4], "score": 0.99,
        }}],
        "error": None,
    }}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
            sentinel.to_string_lossy()
        );

        let worker = PaddleOcrWorker::with_command(
            OCR_PYTHON,
            vec!["-u".into(), "-c".into(), script],
        );
        let res = worker.scan(&OcrWorkerRequest {
            raw_path: Path::new("frame.png"),
            prep_path: None,
            boxes_path: None,
        });
        let _ = std::fs::remove_file(&sentinel);

        let resp = res.expect("should recover after single auto-restart");
        assert_eq!(resp.provider, "DmlExecutionProvider");
        assert_eq!(resp.boxes.len(), 1);
        assert_eq!(resp.boxes[0].text, "UKKO");
    }

    #[test]
    fn scan_fails_after_single_restart_if_worker_keeps_exiting() {
        let worker = PaddleOcrWorker::with_command(
            OCR_PYTHON,
            vec!["-u".into(), "-c".into(), "import sys; sys.exit(2)".into()],
        );
        let err = worker
            .scan(&OcrWorkerRequest {
                raw_path: Path::new("frame.png"),
                prep_path: None,
                boxes_path: None,
            })
            .expect_err("persistent crash must return Err");
        assert!(
            err.contains("stdout") || err.contains("write") || err.contains("read"),
            "unexpected error: {err}"
        );
    }
}
