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
import re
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


def _init_en_engine() -> RapidOCR:
    _redirect_loggers_to_stderr()
    ort_cfg, _ = _select_ort_config()
    params: dict[str, Any] = {
        "Global.use_cls": False,
        "Global.log_level": "warning",
        "Det.engine_type": EngineType.ONNXRUNTIME,
        "Det.lang_type": LangDet.CH,
        "Det.model_type": ModelType.MOBILE,
        "Det.ocr_version": OCRVersion.PPOCRV5,
        "Rec.engine_type": EngineType.ONNXRUNTIME,
        "Rec.lang_type": LangRec.EN,
        "Rec.model_type": ModelType.MOBILE,
        "Rec.ocr_version": OCRVersion.PPOCRV5,
    }
    params.update(ort_cfg)
    ocr = RapidOCR(params=params)
    _redirect_loggers_to_stderr()
    return ocr


def _portau_white_mask(bgr: np.ndarray) -> np.ndarray:
    hsv = cv2.cvtColor(bgr, cv2.COLOR_BGR2HSV)
    return ((hsv[:, :, 2] > 162) & (hsv[:, :, 1] < 72)).astype(np.uint8) * 255


def _portau_find_cards(
    bgr: np.ndarray,
    y0_f: float,
    y1_f: float,
    x0_f: float,
    x1_f: float,
    min_fill: float,
) -> list[tuple[int, int, int, int]]:
    h, w = bgr.shape[:2]
    y0, y1 = max(0, int(h * y0_f)), min(h, int(h * y1_f))
    x0, x1 = max(0, int(w * x0_f)), min(w, int(w * x1_f))
    if y1 <= y0 + 8 or x1 <= x0 + 8:
        return []
    roi = bgr[y0:y1, x0:x1]
    white = _portau_white_mask(roi)
    k_close = cv2.getStructuringElement(
        cv2.MORPH_RECT, (max(3, int(w * 0.006)), max(5, int(h * 0.025)))
    )
    closed = cv2.morphologyEx(white, cv2.MORPH_CLOSE, k_close)
    k_sep = cv2.getStructuringElement(cv2.MORPH_RECT, (max(3, int(w * 0.005)), 1))
    sep = cv2.erode(closed, k_sep, iterations=1)
    contours, _ = cv2.findContours(sep, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    cards: list[tuple[int, int, int, int]] = []
    min_w, min_h = w * 0.032, h * 0.075
    for c in contours:
        rx, ry, rw, rh = cv2.boundingRect(c)
        if rw < min_w or rh < min_h:
            continue
        fill = float(white[ry : ry + rh, rx : rx + rw].mean()) / 255.0
        if fill < min_fill:
            continue
        card_w_est = rh * 0.72
        n_split = max(1, min(4, int(round(rw / max(card_w_est, 1.0)))))
        if n_split > 1 and rw > card_w_est * 1.45:
            # Snap split seams to actual dark valleys between adjacent fanned cards (upper 65%).
            sub_roi = roi[ry : ry + rh, rx : rx + rw]
            sb, sg, sr = (
                sub_roi[:, :, 0].astype(np.int16),
                sub_roi[:, :, 1].astype(np.int16),
                sub_roi[:, :, 2].astype(np.int16),
            )
            pure_w = (
                (sr > 170) & (sg > 170) & (sb > 170) & (np.abs(sr - sb) < 30)
            ).astype(np.uint8)
            col_proj = pure_w[: max(1, int(rh * 0.65)), :].sum(axis=0)
            seams = [0]
            margin = max(2, int(round(rw * 0.045)))
            for k in range(1, n_split):
                approx = int(round(rw * k / float(n_split)))
                lo = max(seams[-1] + 8, approx - margin)
                hi = min(rw - 8, approx + margin)
                if hi > lo:
                    seam = lo + int(np.argmin(col_proj[lo:hi]))
                else:
                    seam = approx
                seams.append(seam)
            seams.append(rw)
            for k in range(n_split):
                sx0, sx1 = seams[k], seams[k + 1]
                if sx1 - sx0 < 10:
                    continue
                cards.append((x0 + rx + sx0, y0 + ry, sx1 - sx0, rh))
        else:
            cards.append((x0 + rx, y0 + ry, rw, rh))
    cards.sort(key=lambda b: b[0])
    return cards


def _portau_deskew_card(card_bgr: np.ndarray) -> np.ndarray:
    hsv = cv2.cvtColor(card_bgr, cv2.COLOR_BGR2HSV)
    paper = ((hsv[:, :, 2] > 155) & (hsv[:, :, 1] < 80)).astype(np.uint8) * 255
    k = cv2.getStructuringElement(cv2.MORPH_RECT, (5, 5))
    paper = cv2.morphologyEx(paper, cv2.MORPH_CLOSE, k)
    cnts, _ = cv2.findContours(paper, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    if not cnts:
        return card_bgr
    c = max(cnts, key=cv2.contourArea)
    (cx, cy), (rw, rh), angle = cv2.minAreaRect(c)
    if rw > rh:
        rw, rh = rh, rw
        angle += 90.0
    if angle > 45.0:
        angle -= 90.0
    elif angle < -45.0:
        angle += 90.0
    if 1.0 < abs(angle) < 25.0:
        m = cv2.getRotationMatrix2D((cx, cy), angle, 1.0)
        rot = cv2.warpAffine(
            card_bgr, m, (card_bgr.shape[1], card_bgr.shape[0]), borderValue=(230, 230, 230)
        )
        x0 = max(0, int(round(cx - rw / 2)))
        y0 = max(0, int(round(cy - rh / 2)))
        x1 = min(rot.shape[1], int(round(cx + rw / 2)))
        y1 = min(rot.shape[0], int(round(cy + rh / 2)))
        if x1 - x0 >= 16 and y1 - y0 >= 20:
            return rot[y0:y1, x0:x1]
    ys, xs = np.where(paper > 0)
    if len(xs) < 20:
        return card_bgr
    return card_bgr[int(ys.min()) : int(ys.max()) + 1, int(xs.min()) : int(xs.max()) + 1]


def _portau_rec_en(
    ocr_en: RapidOCR, crop_bgr: np.ndarray, scale: float, use_min_ch: bool = False
) -> tuple[str, float]:
    if crop_bgr.size == 0 or crop_bgr.shape[0] < 4 or crop_bgr.shape[1] < 4:
        return ("", 0.0)
    up = cv2.resize(crop_bgr, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    gray = np.min(up, axis=2) if use_min_ch else cv2.cvtColor(up, cv2.COLOR_BGR2GRAY)
    lo, hi = np.percentile(gray, [5, 92])
    if hi > lo + 10:
        norm = np.clip((gray.astype(np.float32) - lo) * (255.0 / (hi - lo)), 0, 255).astype(
            np.uint8
        )
    else:
        norm = gray
    clean = cv2.cvtColor(norm, cv2.COLOR_GRAY2BGR)
    pad = cv2.copyMakeBorder(clean, 14, 14, 20, 20, cv2.BORDER_CONSTANT, value=(255, 255, 255))
    res = ocr_en(pad, use_det=False, use_cls=False, use_rec=True)
    if res is not None and res.txts:
        return (str(res.txts[0]).strip(), float(res.scores[0]) if res.scores else 0.0)
    return ("", 0.0)


def _portau_is_court_center(card: np.ndarray) -> bool:
    ch, cw = card.shape[:2]
    ctr = card[int(ch * 0.16) : int(ch * 0.84), int(cw * 0.18) : int(cw * 0.82)]
    if ctr.size == 0:
        return False
    b, g, r = ctr[:, :, 0], ctr[:, :, 1], ctr[:, :, 2]
    dark = (r < 95) & (g < 105) & (b < 95)
    green = (
        (g > 85)
        & (g.astype(np.int16) - r.astype(np.int16) > 14)
        & (g.astype(np.int16) - b.astype(np.int16) > 10)
    )
    return float((dark | green).mean()) > 0.14


def _portau_parse_center(txt: str) -> str | None:
    s = re.sub(r"[^A-Z0-9]", "", txt.strip().upper())
    if s in ("A", "AA"):
        return "A"
    if s in ("10", "IO", "1O", "LO", "I0"):
        return "10"
    if s in ("2", "3", "4", "5", "6", "7", "8", "9"):
        return s
    return None


def _portau_parse_court(txt: str) -> str | None:
    s = re.sub(r"[^A-Z0-9]", "", txt.strip().upper())
    if any(k in s for k in ("JOK", "OKER", "OKE", "KER")) or s == "JK":
        return "JOKER"
    if s in ("J", "Q", "K"):
        return s
    return None


def _portau_parse_court_fuzzy(txt: str, score: float) -> str | None:
    """Maps stylized Warframe court-card corner glyphs when `is_court_center` is already true."""
    raw = txt.strip().upper()
    s = re.sub(r"[^A-Z0-9!)\]]", "", raw)
    if not s:
        return None
    if score >= 0.55 and s in ("1", "I", "L", "T", "!", "7", ")", "]", "J1", "IJ", "JI", "1J"):
        return "J"
    if score >= 0.65 and s in ("O", "0", "G", "QO", "OQ"):
        return "Q"
    return None


def _portau_classify_card(
    ocr_en: RapidOCR, bgr: np.ndarray, box: tuple[int, int, int, int]
) -> tuple[str, float]:
    x, y, w, h = box
    raw_card = bgr[y : y + h, x : x + w]
    card = _portau_deskew_card(raw_card)
    ch, cw = card.shape[:2]
    court = _portau_is_court_center(card)

    if not court:
        # Non-court card (A..10): check upper-center, then top-left, then bottom-right rotated 180°.
        ctr_crop = card[int(ch * 0.14) : int(ch * 0.54), int(cw * 0.20) : int(cw * 0.80)]
        t_ctr, s_ctr = _portau_rec_en(ocr_en, ctr_crop, 3.0)
        r_ctr = _portau_parse_center(t_ctr)
        if r_ctr is not None and s_ctr >= 0.55:
            return (r_ctr, s_ctr)

        tl_crop = card[int(ch * 0.02) : int(ch * 0.24), int(cw * 0.02) : int(cw * 0.26)]
        t_tl, s_tl = _portau_rec_en(ocr_en, tl_crop, 4.0)
        r_tl = _portau_parse_center(t_tl)
        if r_tl is not None and s_tl >= 0.55:
            return (r_tl, s_tl)

        br_crop = cv2.rotate(
            card[int(ch * 0.78) : int(ch * 0.98), int(cw * 0.76) : int(cw * 0.98)],
            cv2.ROTATE_180,
        )
        best_br: tuple[str, float] | None = None
        for use_min in (True, False):
            t_br, s_br = _portau_rec_en(ocr_en, br_crop, 4.0, use_min_ch=use_min)
            r_br = _portau_parse_center(t_br)
            if r_br is not None and s_br >= 0.55 and (best_br is None or s_br > best_br[1]):
                best_br = (r_br, s_br)
        if best_br is not None:
            return best_br

        # Never hallucinate JOKER on a non-court card!
        return ("—", 0.0)

    # Court / Joker card:
    # 1. Explicit vertical "JOKER" check first on left & mirrored right edges.
    j_strip_l = card[int(ch * 0.02) : int(ch * 0.54), int(cw * 0.01) : max(6, int(cw * 0.20))]
    j_strip_r = card[int(ch * 0.46) : int(ch * 0.98), min(cw - 6, int(cw * 0.80)) : int(cw * 0.99)]
    for strip in (j_strip_l, j_strip_r):
        for rot in (cv2.ROTATE_90_CLOCKWISE, cv2.ROTATE_90_COUNTERCLOCKWISE):
            tj, sj = _portau_rec_en(ocr_en, cv2.rotate(strip, rot), 4.0)
            if _portau_parse_court(tj) == "JOKER" and sj >= 0.45:
                return ("JOKER", sj)

    # 2. Exact & fuzzy court corner ranks (J / Q / K) on deskewed + raw card.
    exact_cands: list[tuple[str, float]] = []
    fuzzy_cands: list[tuple[str, float]] = []
    for variant in (card, raw_card):
        vh, vw = variant.shape[:2]
        tl_crop = variant[int(vh * 0.02) : int(vh * 0.22), int(vw * 0.02) : int(vw * 0.24)]
        t_tl, s_tl = _portau_rec_en(ocr_en, tl_crop, 4.0)
        r_tl = _portau_parse_court(t_tl)
        if r_tl is not None:
            exact_cands.append((r_tl, s_tl))
            if s_tl >= 0.70:
                return (r_tl, s_tl)
        else:
            f_tl = _portau_parse_court_fuzzy(t_tl, s_tl)
            if f_tl is not None:
                fuzzy_cands.append((f_tl, s_tl))

        br_crop = cv2.rotate(
            variant[int(vh * 0.78) : int(vh * 0.98), int(vw * 0.76) : int(vw * 0.98)],
            cv2.ROTATE_180,
        )
        t_br, s_br = _portau_rec_en(ocr_en, br_crop, 4.0)
        r_br = _portau_parse_court(t_br)
        if r_br is not None:
            exact_cands.append((r_br, s_br))
            if s_br >= 0.70:
                return (r_br, s_br)
        else:
            f_br = _portau_parse_court_fuzzy(t_br, s_br)
            if f_br is not None:
                fuzzy_cands.append((f_br, s_br))

    if exact_cands:
        exact_cands.sort(key=lambda p: p[1], reverse=True)
        if exact_cands[0][1] >= 0.28:
            return exact_cands[0]

    # Secondary wider top-left corner check (handles slightly shifted fanned cards like Q next to 10).
    tl_wide = card[int(ch * 0.01) : int(ch * 0.24), int(cw * 0.01) : int(cw * 0.26)]
    t_tw, s_tw = _portau_rec_en(ocr_en, tl_wide, 4.0)
    r_tw = _portau_parse_court(t_tw)
    if r_tw is not None and s_tw >= 0.40:
        return (r_tw, s_tw)

    if fuzzy_cands:
        fuzzy_cands.sort(key=lambda p: p[1], reverse=True)
        return fuzzy_cands[0]

    return ("JOKER", 0.5)


def _portau_locate_board(bgr: np.ndarray) -> tuple[float, float, float]:
    h, w = bgr.shape[:2]
    y0, y1 = int(h * 0.34), int(h * 0.62)
    band = bgr[y0:y1, :]
    hsv = cv2.cvtColor(band, cv2.COLOR_BGR2HSV)
    cyan = (
        (hsv[:, :, 0] >= 85)
        & (hsv[:, :, 0] <= 120)
        & (hsv[:, :, 1] > 40)
        & (hsv[:, :, 2] > 60)
    ).astype(np.uint8)
    white = ((hsv[:, :, 2] > 162) & (hsv[:, :, 1] < 72)).astype(np.uint8)

    w_row = white.sum(axis=1)
    c_row = cyan.sum(axis=1)
    if w_row.max() >= w * 0.05:
        # Lock y_board onto solid card bodies rather than the bottom horizontal neon rail.
        w_ys = np.where(w_row > w_row.max() * 0.45)[0]
        y_board = (y0 + 0.5 * (int(w_ys[0]) + int(w_ys[-1]))) / h
    elif c_row.max() > 10:
        c_ys = np.where(c_row > c_row.max() * 0.18)[0]
        y_board = (y0 + 0.5 * (int(c_ys[0]) + int(c_ys[-1]))) / h
    else:
        return (0.085, 0.915, 0.485)

    # Fit a 13-slot comb in the upper-mid board band above the bottom neon rail.
    by0 = max(0, int((y_board - 0.065) * h) - y0)
    by1 = min(band.shape[0], int((y_board + 0.035) * h) - y0)
    if by1 <= by0 + 4:
        return (0.085, 0.915, y_board)
    sig = np.maximum(cyan[by0:by1, :], white[by0:by1, :]).mean(axis=0).astype(np.float32)
    csum = np.concatenate(([0.0], np.cumsum(sig)))

    cx0s = np.linspace(0.485, 0.515, 25, dtype=np.float32)[:, None]
    halfs = np.linspace(0.22, 0.44, 89, dtype=np.float32)[None, :]
    steps = halfs / 6.0
    score = np.zeros((len(cx0s), halfs.shape[1]), dtype=np.float32)
    for i in range(13):
        sx = cx0s + (i - 6) * steps
        ia = np.clip((sx - 0.30 * steps) * w, 0, w).astype(np.int32)
        ib = np.clip((sx + 0.30 * steps) * w, 0, w).astype(np.int32)
        score += (csum[ib] - csum[ia]) / np.maximum(1, ib - ia)
    for i in range(12):
        gx = cx0s + (i - 5.5) * steps
        ia = np.clip((gx - 0.10 * steps) * w, 0, w).astype(np.int32)
        ib = np.clip((gx + 0.10 * steps) * w, 0, w).astype(np.int32)
        score -= 0.7 * (csum[ib] - csum[ia]) / np.maximum(1, ib - ia)

    ri, ci = divmod(int(np.argmax(score)), halfs.shape[1])
    cx0 = float(cx0s[ri, 0])
    half = float(halfs[0, ci])
    return (cx0 - half, cx0 + half, y_board)


def _portau_find_board_slot_card(
    bgr: np.ndarray, sx: float, y_board: float, slot_step: float
) -> tuple[int, int, int, int] | None:
    h, w = bgr.shape[:2]
    x0 = max(0, int(round((sx - 0.45 * slot_step) * w)))
    x1 = min(w, int(round((sx + 0.45 * slot_step) * w)))
    y0 = max(0, int(round((y_board - 0.11) * h)))
    y1 = min(h, int(round((y_board + 0.10) * h)))
    if x1 <= x0 + 8 or y1 <= y0 + 8:
        return None
    white = _portau_white_mask(bgr[y0:y1, x0:x1])
    rh, rw = white.shape
    core = white[int(rh * 0.26) : int(rh * 0.74), int(rw * 0.14) : int(rw * 0.86)]
    if core.size == 0 or float(core.mean()) / 255.0 < 0.28:
        return None
    col_frac = white[int(rh * 0.20) : int(rh * 0.78), :].mean(axis=0) / 255.0
    xs = np.where(col_frac > 0.25)[0]
    if len(xs) < w * 0.025:
        return None
    row_frac = white[: int(rh * 0.85), int(xs[0]) : int(xs[-1]) + 1].mean(axis=1) / 255.0
    ys = np.where(row_frac > 0.18)[0]
    if len(ys) < h * 0.055:
        return None
    return (x0 + int(xs[0]), y0 + int(ys[0]), int(xs[-1] - xs[0] + 1), int(ys[-1] - ys[0] + 1))


def _portau_ocr_strip(
    ocr_ru: RapidOCR, bgr: np.ndarray, x0_f: float, y0_f: float, x1_f: float, y1_f: float
) -> list[tuple[str, float, float, float]]:
    h, w = bgr.shape[:2]
    x0, x1 = max(0, int(w * x0_f)), min(w, int(w * x1_f))
    y0, y1 = max(0, int(h * y0_f)), min(h, int(h * y1_f))
    crop = _preprocess_bgr(bgr[y0:y1, x0:x1])
    res = ocr_ru(crop)
    out: list[tuple[str, float, float, float]] = []
    if res is not None and res.boxes is not None and res.txts is not None:
        scores = res.scores if res.scores is not None else [1.0] * len(res.txts)
        for poly, txt, sc in zip(res.boxes, res.txts, scores):
            xs = [(float(pt[0]) + x0) / w for pt in poly]
            ys = [(float(pt[1]) + y0) / h for pt in poly]
            out.append((str(txt).strip(), (min(xs) + max(xs)) * 0.5, (min(ys) + max(ys)) * 0.5, float(sc)))
    return out


def _handle_portau_request(
    ocr_ru: RapidOCR, ocr_en: RapidOCR, req: dict[str, Any]
) -> dict[str, Any]:
    raw_path = req.get("raw_path")
    if not isinstance(raw_path, str) or not raw_path.strip():
        raise ValueError("missing or invalid 'raw_path'")

    raw_bgr = _read_bgr_unicode(raw_path)
    h, w = raw_bgr.shape[:2]
    if w <= 0 or h <= 0:
        raise ValueError(f"invalid image dimensions: {w}x{h}")

    # 1. Read scores, turn status, and swap buttons strictly from left & bottom-right strips via PaddleOCR.
    left_boxes = _portau_ocr_strip(ocr_ru, raw_bgr, 0.0, 0.0, 0.24, 1.0)
    right_boxes = _portau_ocr_strip(ocr_ru, raw_bgr, 0.70, 0.56, 1.0, 1.0)

    opp_score: int | None = None
    my_score: int | None = None
    my_turn: bool | None = None
    swap_one_xy: list[float] | None = None
    swap_all_xy: list[float] | None = None
    anchor_hits = 0

    for txt, cx, cy, _sc in left_boxes:
        compact = re.sub(r"\s+", "", txt.upper())
        if any(k in compact for k in ("ОЧКИ", "SCORE", "PTS", "POINTS")):
            tail = compact.split(":", 1)[-1] if ":" in compact else re.sub(r"^(ОЧКИ|SCORE|PTS|POINTS)", "", compact)
            tail_digits = tail.translate(str.maketrans({"О": "0", "O": "0", "І": "1", "I": "1", "З": "3", "Б": "6"}))
            m = re.search(r"-?\d+", tail_digits)
            if m:
                val = int(m.group(0))
                if cy < 0.22:
                    opp_score = val
                    anchor_hits += 1
                elif 0.52 <= cy <= 0.82:
                    my_score = val
                    anchor_hits += 1
        if any(k in compact for k in ("ВИГРЕ", "PLAYING", "YOURTURN", "INPLAY")):
            anchor_hits += 1
            my_turn = cy > 0.50
        elif any(k in compact for k in ("ОЖИДАНИЕ", "WAITING")):
            anchor_hits += 1
            if my_turn is None:
                my_turn = cy < 0.50

    for txt, cx, cy, _sc in right_boxes:
        compact = re.sub(r"\s+", "", txt.upper())
        if any(k in compact for k in ("ОБМЕНВСЕХ", "ВСЕХКАРТ", "SWAPALL")):
            swap_all_xy = [round(cx, 5), round(cy, 5)]
            anchor_hits += 1
        elif any(k in compact for k in ("ОБМЕНА", "ПЕРЕТАЩИТ", "DRAGTO", "SWAP")) and "ВСЕХ" not in compact:
            swap_one_xy = [round(max(0.78, min(0.92, cx)), 5), round(max(0.68, min(0.86, cy + 0.025)), 5)]
            anchor_hits += 1

    # 2. Locate 13 board slots dynamically and segment white cards in all 3 rows.
    x_slot0, x_slot12, y_board = _portau_locate_board(raw_bgr)
    slot_step = (x_slot12 - x_slot0) / 12.0
    board_slots_xy = [
        [round(x_slot0 + i * slot_step, 5), round(y_board, 5)] for i in range(13)
    ]

    opp_boxes = _portau_find_cards(
        raw_bgr, max(0.05, y_board - 0.36), max(0.24, y_board - 0.12), 0.24, 0.76, 0.22
    )
    my_boxes = _portau_find_cards(
        raw_bgr, min(0.75, y_board + 0.16), 0.99, 0.22, 0.76, 0.28
    )

    detected = anchor_hits >= 2 and (len(my_boxes) >= 2 or len(opp_boxes) >= 2)
    board = ["empty"] * 13
    opp_hand = ["—"] * 4
    my_hand = ["—"] * 4
    my_hand_xy = [
        [round(0.365 + i * 0.09, 5), round(min(0.90, y_board + 0.35), 5)] for i in range(4)
    ]

    if detected:
        for slot_idx in range(13):
            sx = x_slot0 + slot_idx * slot_step
            box = _portau_find_board_slot_card(raw_bgr, sx, y_board, slot_step)
            if box is None:
                continue
            rank, conf = _portau_classify_card(ocr_en, raw_bgr, box)
            if rank == "JOKER" and (slot_idx < 10 or conf >= 0.60):
                board[slot_idx] = "joker"
            else:
                board[slot_idx] = "normal"

        for i, box in enumerate(opp_boxes[:4]):
            rank, _ = _portau_classify_card(ocr_en, raw_bgr, box)
            opp_hand[i] = rank

        for i, box in enumerate(my_boxes[:4]):
            rank, _ = _portau_classify_card(ocr_en, raw_bgr, box)
            my_hand[i] = rank
            if len(my_boxes) == 4:
                my_hand_xy[i] = [
                    round((box[0] + box[2] * 0.5) / w, 5),
                    round((box[1] + box[3] * 0.5) / h, 5),
                ]

    if swap_one_xy is None:
        swap_one_xy = [0.855, round(min(0.84, y_board + 0.30), 5)]
    if swap_all_xy is None:
        swap_all_xy = [0.862, round(min(0.95, y_board + 0.43), 5)]

    debug_path = req.get("debug_path")
    if isinstance(debug_path, str) and debug_path.strip():
        rgb = cv2.cvtColor(raw_bgr, cv2.COLOR_BGR2RGB)
        img = Image.fromarray(rgb)
        draw = ImageDraw.Draw(img)
        font = _load_font(max(12, int(h * 0.022)))
        for i, (sx, sy) in enumerate(board_slots_xy):
            px, py = int(sx * w), int(sy * h)
            col = (255, 210, 60) if board[i] == "joker" else (80, 255, 140) if board[i] == "normal" else (80, 190, 255)
            draw.rectangle([px - 22, py - 34, px + 22, py + 34], outline=col, width=2)
        for i, box in enumerate(my_boxes[:4]):
            x, y, bw, bh = box
            draw.rectangle([x, y, x + bw, y + bh], outline=(80, 255, 140), width=2)
            draw.text((x + 4, max(0, y - 18)), my_hand[i], fill=(80, 255, 140), font=font)
        for i, box in enumerate(opp_boxes[:4]):
            x, y, bw, bh = box
            draw.rectangle([x, y, x + bw, y + bh], outline=(255, 130, 130), width=2)
            draw.text((x + 4, max(0, y - 18)), opp_hand[i], fill=(255, 130, 130), font=font)
        draw.text(
            (12, 10),
            f"Portau PaddleOCR: det={detected} turn={my_turn} score={my_score}:{opp_score}",
            fill=(255, 230, 90),
            font=font,
        )
        out_p = Path(debug_path)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        img.save(out_p, format="PNG")

    return {
        "detected": detected,
        "board": board,
        "my_hand": my_hand,
        "opp_hand": opp_hand,
        "my_score": my_score,
        "opp_score": opp_score,
        "my_turn": my_turn,
        "board_slots_xy": board_slots_xy,
        "my_hand_xy": my_hand_xy,
        "swap_one_xy": swap_one_xy,
        "swap_all_xy": swap_all_xy,
    }


def main() -> None:
    ocr: RapidOCR | None = None
    ocr_en: RapidOCR | None = None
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
            if req.get("mode") == "portau":
                if ocr_en is None:
                    ocr_en = _init_en_engine()
                portau_out = _handle_portau_request(ocr, ocr_en, req)
                _emit(
                    {
                        "ok": True,
                        "engine": ENGINE_NAME,
                        "provider": active_provider,
                        "boxes": [],
                        "portau": portau_out,
                        "error": None,
                    }
                )
                continue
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
