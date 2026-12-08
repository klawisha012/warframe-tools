# ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision

**Статус:** `Accepted` (спецификация `#148`; подтверждено на реальных кадрах Звёздной карты Бездны: с пропусков `UKKO`/`ATEN` `0/3` до `13/13` распознанных узлов).  
**Уточняет / частично пересматривает:** `ADR-0019`, `ADR-0022`.

Встроенный `Windows.Media.Ocr`, вызывавшийся через одноразовый процесс `PowerShell` из `ocr_scan_image_path`, систематически пропускал мелкие (~12–14 px) белые подписи узлов Звёздной карты на фоне тумана и бликов: на живых кадрах `launch_vision:ukko` подписи `UKKO` и `ATEN` пропадали `3/3` раз, `MOT`/`MITHRA`/`BELENUS`/`MARDUK` рассыпались, а `БЕЗДНА` читалась с искажениями, из-за чего `StarChartLauncherWorker` зацикливался. При этом диагностика сохраняла только сырой PNG и текстовый `ocr.jsonl` без предобработанного кадра и без визуальной разметки распознанных рамок.

Мы полностью заменяем `Windows.Media.Ocr` (PowerShell) долгоживущим Python-воркером поверх `rapidocr` (**PaddleOCR PP-OCRv5**) с GPU-ускорением, визуальной диагностикой и фолдингом омоглифов:

- **Персистентный Python-воркер (`apps/warframe-tas/scripts/ocr_worker.py` ↔ `apps/warframe-tas/src/ui/ocr_worker.rs`)**:
  - Скрипт вшит в бинарник `warframe-tas` через `include_str!`, запускается лениво один раз за сессию под `Mutex` (`PaddleOcrWorker::global()`) и автоматически перезапускается при падении или EOF.
  - Движок: `rapidocr` **PaddleOCR PP-OCRv5** (`ch_PP-OCRv5_det_mobile` + `eslav_PP-OCRv5_rec_mobile`, `use_cls=False`), обмен по `stdin`/`stdout` в формате UTF-8 JSONL (все логи воркера строго в `stderr`).
  - Автовыбор провайдера ONNX Runtime: `CUDAExecutionProvider` → `DmlExecutionProvider` → `CPUExecutionProvider` (8 потоков).
- **Предобработка и визуальные артефакты (`apps/warframe-tas/src/tas/dev_api.rs`)**:
  - За один запрос воркер выполняет мягкую предобработку (`cv2` LAB CLAHE + unsharp → `_prep.png`), распознаёт текст с оценкой `score` и рендерит кириллический оверлей рамок с confidence (`Pillow` поверх `_raw.png` → `_boxes.png`).
  - Артефакты сохраняются в `C:\Users\zwarder\Pictures\warframe-issues\ocr` тройками `ocr_<ts_ms>_<seq:04>_{raw,prep,boxes}.png` с авторотацией последних `100` вызовов; журнал `ocr.jsonl` остаётся append-only и фиксирует `engine`, `provider`, пути всех трёх PNG, `elapsed_ms`, `boxes` (`score`) и `error`.
- **Нормализация и сопоставление (`apps/warframe-tas/src/ui_vision.rs`)**:
  - В `find_ui_label` добавлен фолдинг визуальных омоглифов (`eslav` кириллица↔латиница `А/A`, `В/B`, `Е/E`, `К/K`, `М/M`, `Н/H`, `О/O`, `Р/P`, `С/C`, `Т/T`, `У/Y`, `Х/X` и `3→З` внутри буквенных токенов) и сравнение без пробелов для многословных алиасов (`УМЕНЬШИТЬМАСШТАБ` → `УМЕНЬШИТЬ МАСШТАБ`).
  - `ModalVisionWorker` (60–120 Гц пиксельные эвристики для мини-игр и голосования) остаётся без изменений и не переводится на OCR.

## Considered Options

- **`Windows.Media.Ocr` + предобработка изображения (`cv2` / апскейл)**: отвергнуто — движок WinRT продолжает терять мелкие ~12–14 px подписи на шумном полупрозрачном фоне, не возвращает confidence `score` и зависит от системных языковых пакетов Windows.
- **Нативный Rust-порт (`ort` + DBNet/CTC пре- и постпроцессинг в `warframe-tas.exe`)**: отвергнуто — утяжеляет Rust-сборку и дублирует нетривиальный DBNet-пайплайн `rapidocr` ради низкочастотного UI-пути запуска миссий, который не находится в 60/250 Гц контуре.
- **Одноразовый запуск Python на каждый OCR-вызов**: отвергнуто — холодный старт интерпретатора и повторная загрузка ONNX/CUDA-весов на каждый кадр добавляют секунды задержки вместо десятков миллисекунд у персистентного JSONL-воркера.
- **Полный фреймворк `paddlepaddle`**: отвергнуто — тяжёлая установка, хрупкие CUDA-зависимости на Windows и избыточный рантайм при наличии компактного `rapidocr` поверх `onnxruntime`.

## Consequences

- На реальных кадрах Звёздной карты Бездны распознаются `13/13` узлов (включая `UKKO`, `ATEN`, `MOT`, `MITHRA`, `BELENUS`, `MARDUK` и `БЕЗДНА`), устраняя зацикливание `StarChartLauncherWorker`.
- Легаси-вызов `Windows.Media.Ocr` через PowerShell полностью удаляется из `apps/warframe-tas/src/ui_vision.rs`; `warframe-tas.exe` не получает зависимости от `ort`/ONNX и сохраняет нулевое влияние на 60/250 Гц контуры.
- Появляется рантайм-зависимость на локальное окружение Windows: Python 3.13 с установленными `rapidocr`, `opencv-python`, `Pillow` и `onnxruntime-gpu` (или `onnxruntime-directml`, с автоматическим фолбэком на `CPUExecutionProvider`).
- На Linux (`ADR-0029`) демон запускает `python3`; `onnxruntime-directml` остаётся только для Windows, порядок провайдеров CUDA → CPU. Установка (CPU): `python3 -m pip install rapidocr onnxruntime opencv-python-headless Pillow numpy` в venv, который должен быть в `PATH` демона; при первом запуске `rapidocr` скачивает модели (~12,7 МБ).
- Каждый OCR-вызов оставляет воспроизводимую тройку `_raw`/`_prep`/`_boxes` с автоматическим лимитом хранения в `100` последних вызовов и полным append-only журналом `ocr.jsonl`.
