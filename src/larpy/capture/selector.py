"""Interactive region selector overlay (runs as an isolated helper subprocess)."""

from __future__ import annotations

import contextlib
import json
import sys
from pathlib import Path


def normalize_region(
    x1: int,
    y1: int,
    x2: int,
    y2: int,
    width: int,
    height: int,
) -> tuple[int, int, int, int] | None:
    """Normalize drag coordinates into ``(x, y, w, h)`` clamped to the image bounds."""
    if width <= 0 or height <= 0:
        return None
    left = max(0, min(width, min(x1, x2)))
    top = max(0, min(height, min(y1, y2)))
    right = max(0, min(width, max(x1, x2)))
    bottom = max(0, min(height, max(y1, y2)))
    region_width = right - left
    region_height = bottom - top
    if region_width < 4 or region_height < 4:
        return None
    return left, top, region_width, region_height


def run_selector(image_path: Path, output_path: Path) -> int:
    """Show a dimmed screenshot overlay, letting the user drag a region."""
    import tkinter as tk

    from PIL import Image, ImageTk

    image = Image.open(image_path)
    image.load()
    img_width, img_height = image.size

    root = tk.Tk()
    root.title("L.A.R.P.Y. — select a region (Esc to cancel)")
    root.overrideredirect(True)
    root.attributes("-topmost", True)
    root.geometry(f"{img_width}x{img_height}+0+0")

    with contextlib.suppress(tk.TclError):
        root.attributes("-fullscreen", True)

    canvas = tk.Canvas(root, width=img_width, height=img_height, highlightthickness=0, bd=0)
    canvas.pack(fill="both", expand=True)
    photo = ImageTk.PhotoImage(image)
    canvas.create_image(0, 0, image=photo, anchor="nw")

    state: dict[str, object] = {"start": None, "rect": None, "result": None}

    dim_top = canvas.create_rectangle(0, 0, img_width, img_height, fill="#000000", stipple="gray50")
    selection = canvas.create_rectangle(0, 0, 0, 0, outline="#5eead4", width=2, state="hidden")
    hint = canvas.create_rectangle(12, 12, 370, 42, fill="#0b1117", outline="#2a3b4a")
    hint_text = canvas.create_text(
        22,
        27,
        anchor="w",
        fill="#d6e2ea",
        font=("TkFixedFont", 10),
        text="Drag to select · Esc / right-click to cancel",
    )
    canvas.tag_raise(dim_top)
    canvas.tag_raise(selection)
    canvas.tag_raise(hint)
    canvas.tag_raise(hint_text)

    def finish(region: tuple[int, int, int, int] | None) -> None:
        state["result"] = region
        if region is None:
            payload: dict[str, object] = {"cancelled": True}
        else:
            x, y, w, h = region
            payload = {"cancelled": False, "x": x, "y": y, "width": w, "height": h}
        try:
            output_path.write_text(json.dumps(payload), encoding="utf-8")
        finally:
            root.destroy()

    def on_press(event: tk.Event) -> None:
        if getattr(event, "num", None) == 3:
            finish(None)
            return
        state["start"] = (int(event.x), int(event.y))
        canvas.coords(selection, event.x, event.y, event.x, event.y)
        canvas.itemconfigure(selection, state="normal")

    def on_drag(event: tk.Event) -> None:
        start = state["start"]
        if not isinstance(start, tuple):
            return
        x1, y1 = start
        canvas.coords(selection, x1, y1, event.x, event.y)

    def on_release(event: tk.Event) -> None:
        start = state["start"]
        if not isinstance(start, tuple):
            return
        x1, y1 = start
        region = normalize_region(x1, y1, int(event.x), int(event.y), img_width, img_height)
        if region is None:
            state["start"] = None
            canvas.itemconfigure(selection, state="hidden")
            return
        finish(region)

    def on_cancel(_event: tk.Event | None = None) -> None:
        finish(None)

    canvas.bind("<ButtonPress-1>", on_press)
    canvas.bind("<B1-Motion>", on_drag)
    canvas.bind("<ButtonRelease-1>", on_release)
    canvas.bind("<ButtonPress-3>", on_cancel)
    root.bind("<Escape>", on_cancel)
    root.protocol("WM_DELETE_WINDOW", on_cancel)
    root.focus_force()
    root.mainloop()
    return 0


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 2:
        print("usage: selector.py IMAGE_PATH OUTPUT_JSON", file=sys.stderr)
        return 2
    return run_selector(Path(args[0]), Path(args[1]))


if __name__ == "__main__":
    raise SystemExit(main())
