#!/usr/bin/env bash
# Install L.A.R.P.Y.'s optional Pix2Text OCR stack with CPU-only PyTorch.
# Run inside the project's activated virtual environment:
#   bash scripts/install-ocr-cpu.sh
set -euo pipefail

PYTHON_BIN="${PYTHON:-python}"

"${PYTHON_BIN}" -m pip install --upgrade pip

# PyPI's Linux torch wheels may bundle CUDA/NVIDIA runtime libraries.
# Install the official CPU wheels first; the subsequent Pix2Text install
# reuses these already-satisfied torch dependencies.
"${PYTHON_BIN}" -m pip install \
  --index-url https://download.pytorch.org/whl/cpu \
  torch torchvision

"${PYTHON_BIN}" -m pip install -e ".[ocr]"
if ! "${PYTHON_BIN}" -m pip check; then
  echo "Warning: pip reported package conflicts; verifying the actual OCR imports below."
fi

"${PYTHON_BIN}" - <<'PY'
import torch
from importlib.metadata import version
from transformers.utils import is_tf_available
from pix2text import Pix2Text

print(f"PyTorch: {torch.__version__}")
print(f"Pix2Text: {version('pix2text')}")
print(f"Transformers: {version('transformers')}")
print(f"Hugging Face Hub: {version('huggingface-hub')}")
print(f"Transformers compatibility import: {is_tf_available()}")
print(f"Pix2Text import: {Pix2Text.__name__}")
print(f"CUDA build: {torch.version.cuda}")
print(f"CUDA available: {torch.cuda.is_available()}")

if torch.version.cuda is not None:
    raise SystemExit(
        "A CUDA-enabled PyTorch build was installed. "
        "Re-run scripts/install-ocr-cpu.sh in a clean virtual environment."
    )
print("CPU-only PyTorch confirmed.")
PY
