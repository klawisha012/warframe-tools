"""Persistent PaddleOCR PP-OCRv5 GPU/CPU worker over stdin/stdout UTF-8 JSONL.

Dependencies (Windows): rapidocr, opencv-python, Pillow, onnxruntime-gpu
    (or onnxruntime-directml, which is Windows-only; falls back to CPU).
Dependencies (Linux, CPU): python3 -m pip install rapidocr onnxruntime opencv-python-headless Pillow numpy
    (swap onnxruntime for onnxruntime-gpu for CUDA; DirectML is never used outside Windows).
"""

from __future__ import annotations

import importlib.util
import json
import logging
import os
import site
import sys
from pathlib import Path
from typing import Any

# Reserve the original stdout strictly for single-line JSONL protocol responses;
# redirect sys.stdout to sys.stderr so library prints never corrupt the pipe.
_PROTO_OUT = sys.stdout
if hasattr(_PROTO_OUT, "reconfigure"):
    _PROTO_OUT.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
if hasattr(sys.stdin, "reconfigure"):
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
if hasattr(sys.stderr, "reconfigure"):
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
sys.stdout = sys.stderr


def _register_cuda_dll_dirs() -> None:
    """Expose bundled cuDNN/CUDA DLLs (e.g. torch/lib or nvidia/*/bin) to onnxruntime-gpu on Windows."""
    if os.name != "nt":
        return
    candidates: list[Path] = []
    torch_spec = importlib.util.find_spec("torch")
    if torch_spec and torch_spec.submodule_search_locations:
        for loc in torch_spec.submodule_search_locations:
            candidates.append(Path(loc) / "lib")
    for sp in site.getsitepackages():
        nvidia_dir = Path(sp) / "nvidia"
        if nvidia_dir.is_dir():
            for sub in ("cudnn", "cublas", "cuda_runtime"):
                candidates.append(nvidia_dir / sub / "bin")
    path_parts = os.environ.get("PATH", "").split(os.pathsep)
    seen = {p.lower() for p in path_parts if p}
    added: list[str] = []
    for d in candidates:
        if d.is_dir():
            ds = str(d)
            if hasattr(os, "add_dll_directory"):
                try:
                    os.add_dll_directory(ds)
                except OSError:
                    pass
            if ds.lower() not in seen:
                seen.add(ds.lower())
                added.append(ds)
    if added:
        os.environ["PATH"] = os.pathsep.join(added + path_parts)


_register_cuda_dll_dirs()

import cv2
import numpy as np
import onnxruntime as ort
from PIL import Image, ImageDraw, ImageFont
from rapidocr import EngineType, LangDet, LangRec, ModelType, OCRVersion, RapidOCR

ENGINE_NAME = "paddleocr-ppocrv5"
_FONT_CANDIDATES = (
    (r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\arial.ttf")
    if os.name == "nt"
    # Linux: Arch (TTF/), Debian/Ubuntu (truetype/dejavu/), Noto.
    else (
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    )
)


def _redirect_loggers_to_stderr() -> None:
    root = logging.getLogger()
    for handler in root.handlers:
        if isinstance(handler, logging.StreamHandler):
            handler.setStream(sys.stderr)
    rapid_logger = logging.getLogger("RapidOCR")
    for handler in rapid_logger.handlers:
        if isinstance(handler, logging.StreamHandler):
            handler.setStream(sys.stderr)


def _select_ort_config() -> tuple[dict[str, Any], str]:
    available = ort.get_available_providers()
    # Keep 8-thread CPU config active even when GPU is requested so an ORT runtime fallback stays fast.
    cfg: dict[str, Any] = {
        "EngineConfig.onnxruntime.intra_op_num_threads": 8,
        "EngineConfig.onnxruntime.inter_op_num_threads": 1,
    }
    if "CUDAExecutionProvider" in available:
        cfg["EngineConfig.onnxruntime.use_cuda"] = True
        return cfg, "CUDAExecutionProvider"
    # DirectML only exists on Windows; on Linux the order is CUDA -> CPU.
    if os.name == "nt" and "DmlExecutionProvider" in available:
        cfg["EngineConfig.onnxruntime.use_dml"] = True
        return cfg, "DmlExecutionProvider"
    return cfg, "CPUExecutionProvider"


def _probe_active_provider(ocr: Any, fallback: str) -> str:
    try:
        providers = ocr.text_det.session.session.get_providers()
        if providers:
            return str(providers[0])
    except Exception:
        pass
    return fallback


def _init_engine() -> tuple[RapidOCR, str]:
    _redirect_loggers_to_stderr()
    ort_cfg, expected_provider = _select_ort_config()
    params: dict[str, Any] = {
        "Global.use_cls": False,
        "Global.log_level": "warning",
        "Det.engine_type": EngineType.ONNXRUNTIME,
        "Det.lang_type": LangDet.CH,
        "Det.model_type": ModelType.MOBILE,
        "Det.ocr_version": OCRVersion.PPOCRV5,
        "Rec.engine_type": EngineType.ONNXRUNTIME,
        "Rec.lang_type": LangRec.ESLAV,
        "Rec.model_type": ModelType.MOBILE,
        "Rec.ocr_version": OCRVersion.PPOCRV5,
    }
    params.update(ort_cfg)
    ocr = RapidOCR(params=params)
    _redirect_loggers_to_stderr()
    active_provider = _probe_active_provider(ocr, expected_provider)
    return ocr, active_provider


def _read_bgr_unicode(path: str) -> np.ndarray:
    p = Path(path)
    if not p.is_file():
        raise FileNotFoundError(f"raw_path not found: {path}")
    raw_bytes = np.fromfile(str(p), dtype=np.uint8)
    img = cv2.imdecode(raw_bytes, cv2.IMREAD_COLOR)
    if img is None or img.size == 0:
        raise ValueError(f"failed to decode image: {path}")
    return img


def _write_png_unicode(path: str, bgr: np.ndarray) -> None:
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    ok, encoded = cv2.imencode(".png", bgr)
    if not ok:
        raise ValueError(f"failed to encode PNG: {path}")
    p.write_bytes(encoded.tobytes())


def _preprocess_bgr(raw_bgr: np.ndarray) -> np.ndarray:
    lab = cv2.cvtColor(raw_bgr, cv2.COLOR_BGR2LAB)
    l_ch, a_ch, b_ch = cv2.split(lab)
    clahe = cv2.createCLAHE(clipLimit=2.0, tileGridSize=(8, 8))
    l_eq = clahe.apply(l_ch)
    clahe_bgr = cv2.cvtColor(cv2.merge((l_eq, a_ch, b_ch)), cv2.COLOR_LAB2BGR)
    blur = cv2.GaussianBlur(clahe_bgr, (0, 0), sigmaX=1.0, sigmaY=1.0)
    return cv2.addWeighted(clahe_bgr, 1.35, blur, -0.35, 0)


def _load_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for candidate in _FONT_CANDIDATES:
        try:
            if Path(candidate).is_file():
                return ImageFont.truetype(candidate, size=size)
        except Exception:
            continue
    return ImageFont.load_default()


def _box_color(score: float) -> tuple[int, int, int]:
    if score >= 0.85:
        return (40, 235, 110)
    if score >= 0.60:
        return (255, 195, 40)
    return (255, 80, 80)


def _render_boxes(
    raw_bgr: np.ndarray,
    boxes: list[dict[str, Any]],
    boxes_path: str,
) -> None:
    h, w = raw_bgr.shape[:2]
    rgb = cv2.cvtColor(raw_bgr, cv2.COLOR_BGR2RGB)
    img = Image.fromarray(rgb)
    draw = ImageDraw.Draw(img)
    font_size = max(12, min(18, int(round(h * 0.015))))
    font = _load_font(font_size)

    for box in boxes:
        x0 = int(round(box["min_x"] * w))
        y0 = int(round(box["min_y"] * h))
        x1 = int(round(box["max_x"] * w))
        y1 = int(round(box["max_y"] * h))
        score = float(box["score"])
        color = _box_color(score)
        draw.rectangle([x0, y0, x1, y1], outline=color, width=2)

        label = f"{box['text']} ({score:.2f})"
        tb = draw.textbbox((0, 0), label, font=font)
        tw = tb[2] - tb[0]
        th = tb[3] - tb[1]
        lx = max(0, min(x0, max(0, w - tw - 6)))
        ly = y0 - th - 4 if y0 - th - 4 >= 0 else min(h - th - 2, y1 + 2)
        ly = max(0, ly)
        draw.rectangle([lx, ly, lx + tw + 4, ly + th + 3], fill=(10, 14, 20))
        draw.text((lx + 2, ly + 1), label, fill=color, font=font)

    out_path = Path(boxes_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path, format="PNG")


def _handle_request(ocr: RapidOCR, req: dict[str, Any]) -> list[dict[str, Any]]:
    raw_path = req.get("raw_path")
    if not isinstance(raw_path, str) or not raw_path.strip():
        raise ValueError("missing or invalid 'raw_path'")

    raw_bgr = _read_bgr_unicode(raw_path)
    h, w = raw_bgr.shape[:2]
    if w <= 0 or h <= 0:
        raise ValueError(f"invalid image dimensions: {w}x{h}")

    prep_bgr = _preprocess_bgr(raw_bgr)
    prep_path = req.get("prep_path")
    if isinstance(prep_path, str) and prep_path.strip():
        _write_png_unicode(prep_path, prep_bgr)

    result = ocr(prep_bgr)
    boxes_out: list[dict[str, Any]] = []
    if result is not None and result.boxes is not None and result.txts is not None:
        scores = result.scores if result.scores is not None else [1.0] * len(result.txts)
        for poly, txt, score in zip(result.boxes, result.txts, scores):
            text = str(txt).strip()
            if not text:
                continue
            xs = [float(pt[0]) for pt in poly]
            ys = [float(pt[1]) for pt in poly]
            min_x = max(0.0, min(1.0, min(xs) / w))
            min_y = max(0.0, min(1.0, min(ys) / h))
            max_x = max(0.0, min(1.0, max(xs) / w))
            max_y = max(0.0, min(1.0, max(ys) / h))
            boxes_out.append(
                {
                    "text": text,
                    "min_x": round(min_x, 6),
                    "min_y": round(min_y, 6),
                    "max_x": round(max_x, 6),
                    "max_y": round(max_y, 6),
                    "center": [
                        round((min_x + max_x) * 0.5, 6),
                        round((min_y + max_y) * 0.5, 6),
                    ],
                    "score": round(float(score), 4),
                }
            )

    boxes_path = req.get("boxes_path")
    if isinstance(boxes_path, str) and boxes_path.strip():
        _render_boxes(raw_bgr, boxes_out, boxes_path)

    return boxes_out


def _emit(payload: dict[str, Any]) -> None:
    _PROTO_OUT.write(json.dumps(payload, ensure_ascii=False) + "\n")
    _PROTO_OUT.flush()


def main() -> None:
    ocr: RapidOCR | None = None
    active_provider = "none"
    # Eagerly initialize CUDA/ONNX on worker startup so background warmup absorbs cold-start latency.
    try:
        ocr, active_provider = _init_engine()
    except Exception as exc:
        print(f"ocr worker init failed (will retry on request): {exc}", file=sys.stderr, flush=True)

    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        if ocr is None:
            try:
                ocr, active_provider = _init_engine()
            except Exception as exc:
                init_error = f"ocr worker init failed: {exc}"
                print(init_error, file=sys.stderr, flush=True)
                _emit(
                    {
                        "ok": False,
                        "engine": ENGINE_NAME,
                        "provider": active_provider,
                        "boxes": [],
                        "error": init_error,
                    }
                )
                continue
        try:
            req = json.loads(line)
            if not isinstance(req, dict):
                raise ValueError("request must be a JSON object")
            boxes = _handle_request(ocr, req)
            _emit(
                {
                    "ok": True,
                    "engine": ENGINE_NAME,
                    "provider": active_provider,
                    "boxes": boxes,
                    "error": None,
                }
            )
        except Exception as exc:
            _emit(
                {
                    "ok": False,
                    "engine": ENGINE_NAME,
                    "provider": active_provider,
                    "boxes": [],
                    "error": str(exc),
                }
            )


if __name__ == "__main__":
    main()
