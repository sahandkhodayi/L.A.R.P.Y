"""Linux / WSLg local screen capture with tool detection and honest fallbacks."""

from __future__ import annotations

import io
import os
import shutil
import subprocess
import tempfile
from collections.abc import Callable, Mapping
from datetime import UTC, datetime
from pathlib import Path

from larpy.capture.base import CaptureCapabilities, RawCapture
from larpy.capture.selector_runner import select_region_with_tk, tkinter_available
from larpy.capture.store import validate_image_bytes
from larpy.capture.wsl import detect_wsl_environment, wsl_capture_notes
from larpy.errors import CaptureError

WhichFunc = Callable[[str], str | None]


def _wayland_ok(env: Mapping[str, str], runtime_dir: str | None) -> bool:
    wayland = env.get("WAYLAND_DISPLAY", "").strip()
    if not wayland:
        return False
    if os.path.isabs(wayland):
        return Path(wayland).exists()
    runtime = runtime_dir or env.get("XDG_RUNTIME_DIR", "")
    if runtime:
        return (Path(runtime) / wayland).exists()
    return False


def _x11_ok(env: Mapping[str, str], x11_dir: Path | None) -> bool:
    display = env.get("DISPLAY", "").strip()
    if not display:
        return False
    if not display.startswith(":"):
        return True
    number = display[1:].split(".", 1)[0]
    if not number.isdigit():
        return False
    directory = Path("/tmp/.X11-unix") if x11_dir is None else x11_dir
    return (directory / f"X{int(number)}").exists()


class LinuxCaptureAdapter:
    """Capture via Wayland tools, common X11 tools, or X11 full + Tk selector."""

    name = "linux"

    def __init__(
        self,
        *,
        env: Mapping[str, str] | None = None,
        which: WhichFunc = shutil.which,
        tk_tools_available: bool | None = None,
        runtime_dir: str | None = None,
        x11_dir: Path | None = None,
        wayland_available: bool | None = None,
        x11_available: bool | None = None,
        is_wsl: bool | None = None,
        wslg: bool | None = None,
        display_backend: str = "Linux desktop",
    ) -> None:
        self._env = dict(os.environ if env is None else env)
        self._which = which
        self._tk = tkinter_available() if tk_tools_available is None else tk_tools_available
        self._runtime_dir = runtime_dir or self._env.get("XDG_RUNTIME_DIR", "")
        self._x11_dir = x11_dir
        self._wayland = (
            _wayland_ok(self._env, self._runtime_dir)
            if wayland_available is None
            else wayland_available
        )
        self._x11 = _x11_ok(self._env, self._x11_dir) if x11_available is None else x11_available
        detected_is_wsl, detected_wslg = detect_wsl_environment(self._env)
        self._is_wsl = detected_is_wsl if is_wsl is None else is_wsl
        self._wslg = detected_wslg if wslg is None else wslg
        self._tools = {
            tool: bool(which(tool))
            for tool in (
                "grim",
                "slurp",
                "gnome-screenshot",
                "spectacle",
                "scrot",
                "xfce4-screenshooter",
                "import",
            )
        }
        self._display_backend = display_backend

    def _wayland_fullscreen_command(self) -> list[str] | None:
        if self._wayland and self._tools["grim"]:
            return ["grim", "-t", "png", "-"]
        return None

    def _x11_fullscreen_method(self) -> tuple[str, str] | None:
        if not self._x11:
            return None
        if self._tools["gnome-screenshot"]:
            return "gnome-screenshot", "gnome-screenshot"
        if self._tools["spectacle"]:
            return "spectacle", "spectacle"
        if self._tools["scrot"]:
            return "scrot", "scrot"
        if self._tools["xfce4-screenshooter"]:
            return "xfce4-screenshooter", "xfce4-screenshooter"
        if self._tools["import"]:
            return "import", "imagemagick-import"
        return None

    def _x11_region_tool_method(self) -> tuple[str, str] | None:
        if not self._x11:
            return None
        if self._tools["gnome-screenshot"]:
            return "gnome-screenshot", "gnome-screenshot"
        if self._tools["spectacle"]:
            return "spectacle", "spectacle"
        if self._tools["scrot"]:
            return "scrot", "scrot"
        if self._tools["xfce4-screenshooter"]:
            return "xfce4-screenshooter", "xfce4-screenshooter"
        return None

    def _wayland_region_method(self) -> tuple[str, str] | None:
        if self._wayland and self._tools["grim"] and self._tools["slurp"]:
            return "grim", "wayland-grim-slurp"
        return None

    def _x11_tk_region_method(self) -> tuple[str, str] | None:
        if self._x11 and self._tk and self._x11_fullscreen_method() is not None:
            return self._x11_fullscreen_method() or ("", "")
        return None

    def capabilities(self) -> CaptureCapabilities:
        methods: list[str] = []
        wayland_fullscreen = self._wayland_fullscreen_command() is not None
        wayland_region = self._wayland_region_method() is not None
        x11_fullscreen = self._x11_fullscreen_method()
        x11_region_tool = self._x11_region_tool_method()
        x11_tk_region = self._x11_tk_region_method()

        if wayland_fullscreen:
            methods.append("wayland-grim")
        if wayland_region:
            methods.append("wayland-grim-slurp")
        if x11_fullscreen is not None:
            methods.append(f"x11-{x11_fullscreen[1]}")
        if x11_region_tool is not None:
            methods.append(f"x11-{x11_region_tool[1]}-region")
        if x11_tk_region is not None:
            methods.append(f"x11-{x11_tk_region[1]}-tk-region")

        fullscreen = wayland_fullscreen or x11_fullscreen is not None
        region = wayland_region or x11_region_tool is not None or x11_tk_region is not None
        notes: list[str] = list(wsl_capture_notes(self._is_wsl, self._wslg))
        if not fullscreen and not region:
            if not self._wayland and not self._x11:
                notes.append(
                    "No graphical display detected (WAYLAND_DISPLAY/DISPLAY); "
                    "use Import image instead."
                )
            else:
                notes.append(
                    "No supported screenshot tool found. On Wayland install `grim` and "
                    "`slurp`; on X11 install `gnome-screenshot`, `spectacle`, `scrot`, or "
                    "ImageMagick (`import`). Import image always works."
                )
        elif self._wayland and not (wayland_fullscreen or wayland_region):
            notes.append(
                "Wayland session detected but grim/slurp are unavailable; falling back to "
                "XWayland capture, which may not see native Wayland windows."
            )
        if (
            self._wayland
            and self._env.get("XDG_SESSION_TYPE", "").lower() == "wayland"
            and not self._tk
        ):
            notes.append("Wayland global screen capture may prompt for desktop portal permission.")
        return CaptureCapabilities(
            platform="linux",
            region=bool(region),
            fullscreen=bool(fullscreen),
            methods=tuple(methods),
            notes=tuple(notes),
        )

    def _run_capture_tool(
        self,
        command: list[str],
        output_path: Path,
        *,
        timeout: float = 60.0,
        selection: bool = False,
    ) -> bytes | None:
        try:
            completed = subprocess.run(
                command,
                capture_output=True,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise CaptureError("Screen capture timed out.") from exc
        except OSError as exc:
            raise CaptureError("Could not start the system screenshot tool.") from exc
        if completed.returncode != 0:
            stderr = completed.stderr.decode("utf-8", errors="replace").strip().lower()
            if selection and not output_path.is_file():
                if any(
                    marker in stderr
                    for marker in ("permission", "denied", "not supported", "wayland", "failed")
                ):
                    raise CaptureError(
                        "Screen capture failed or was not permitted by the desktop session."
                    )
                return None
            raise CaptureError(
                "Screen capture failed. Check desktop screenshot permissions or install a "
                "supported screenshot tool."
            )
        if not output_path.is_file():
            if selection:
                return None
            raise CaptureError("The screenshot tool did not produce an image.")
        try:
            return output_path.read_bytes()
        except OSError as exc:
            raise CaptureError("Could not read the captured screenshot.") from exc
        finally:
            output_path.unlink(missing_ok=True)

    def _capture_x11_fullscreen_bytes(self) -> tuple[bytes, str]:
        method = self._x11_fullscreen_method()
        if method is None:
            raise CaptureError("No supported X11 screenshot tool is available.")
        tool, label = method
        with tempfile.TemporaryDirectory(prefix="larpy-capture-") as temp_dir:
            output_path = Path(temp_dir) / "screen.png"
            if tool == "gnome-screenshot":
                command = ["gnome-screenshot", "-f", str(output_path)]
            elif tool == "spectacle":
                command = ["spectacle", "-b", "-n", "-f", "-o", str(output_path)]
            elif tool == "scrot":
                command = ["scrot", str(output_path)]
            elif tool == "xfce4-screenshooter":
                command = ["xfce4-screenshooter", "-f", "-s", str(output_path)]
            else:
                command = ["import", "-window", "root", str(output_path)]
            data = self._run_capture_tool(command, output_path, timeout=60.0)
            if data is None:
                raise CaptureError("Screen capture did not produce an image.")
            return data, label

    def capture_fullscreen(self) -> RawCapture:
        wayland_command = self._wayland_fullscreen_command()
        if wayland_command is not None:
            try:
                completed = subprocess.run(
                    wayland_command, capture_output=True, timeout=60.0, check=False
                )
            except subprocess.TimeoutExpired as exc:
                raise CaptureError("Screen capture timed out.") from exc
            except OSError as exc:
                raise CaptureError("Could not start grim.") from exc
            if completed.returncode != 0 or not completed.stdout:
                raise CaptureError(
                    "Wayland screen capture failed. Check compositor permissions or install "
                    "grim/slurp."
                )
            data = completed.stdout
            method = "wayland-grim"
        else:
            data, label = self._capture_x11_fullscreen_bytes()
            method = f"x11-{label}"
        width, height, _ = validate_image_bytes(data)
        return RawCapture(
            image_bytes=data,
            image_format="PNG",
            width=width,
            height=height,
            source_kind="screen_full",
            method=method,
            display_backend=self._display_backend,
            captured_at=datetime.now(UTC),
        )

    def _select_region_wayland(self) -> RawCapture | None:
        try:
            selected = subprocess.run(["slurp"], capture_output=True, timeout=600.0, check=False)
        except subprocess.TimeoutExpired as exc:
            raise CaptureError("Region selection timed out.") from exc
        except OSError as exc:
            raise CaptureError("Could not start slurp.") from exc
        if selected.returncode != 0 or not selected.stdout.strip():
            return None
        geometry = selected.stdout.decode("utf-8", errors="replace").strip()
        if not geometry or "\x00" in geometry or len(geometry) > 100:
            return None
        try:
            completed = subprocess.run(
                ["grim", "-g", geometry, "-t", "png", "-"],
                capture_output=True,
                timeout=60.0,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise CaptureError("Screen capture timed out.") from exc
        except OSError as exc:
            raise CaptureError("Could not start grim.") from exc
        if completed.returncode != 0 or not completed.stdout:
            raise CaptureError("Wayland region capture failed.")
        data = completed.stdout
        width, height, _ = validate_image_bytes(data)
        return RawCapture(
            image_bytes=data,
            image_format="PNG",
            width=width,
            height=height,
            source_kind="screen_region",
            method="wayland-grim-slurp",
            display_backend=self._display_backend,
            captured_at=datetime.now(UTC),
        )

    def _select_region_x11_tool(self) -> RawCapture | None:
        method = self._x11_region_tool_method()
        if method is None:
            return None
        tool, label = method
        with tempfile.TemporaryDirectory(prefix="larpy-region-") as temp_dir:
            output_path = Path(temp_dir) / "region.png"
            if tool == "gnome-screenshot":
                command = ["gnome-screenshot", "-a", "-f", str(output_path)]
            elif tool == "spectacle":
                command = ["spectacle", "-r", "-b", "-n", "-o", str(output_path)]
            elif tool == "scrot":
                command = ["scrot", "-s", str(output_path)]
            else:
                command = ["xfce4-screenshooter", "-r", "-s", str(output_path)]
            data = self._run_capture_tool(command, output_path, timeout=600.0, selection=True)
        if data is None:
            return None
        width, height, _ = validate_image_bytes(data)
        return RawCapture(
            image_bytes=data,
            image_format="PNG",
            width=width,
            height=height,
            source_kind="screen_region",
            method=f"x11-{label}-region",
            display_backend=self._display_backend,
            captured_at=datetime.now(UTC),
        )

    def _select_region_x11_tk(self) -> RawCapture | None:
        full_bytes, label = self._capture_x11_fullscreen_bytes()
        full_width, full_height, _ = validate_image_bytes(full_bytes)
        from PIL import Image

        with tempfile.TemporaryDirectory(prefix="larpy-region-") as temp_dir:
            screenshot_path = Path(temp_dir) / "full.png"
            screenshot_path.write_bytes(full_bytes)
            region = select_region_with_tk(screenshot_path)
        if region is None:
            return None
        x, y, width, height = region
        with Image.open(io.BytesIO(full_bytes)) as image:
            image.load()
            width = min(width, full_width)
            height = min(height, full_height)
            x = max(0, min(x, full_width - 1))
            y = max(0, min(y, full_height - 1))
            width = min(width, full_width - x)
            height = min(height, full_height - y)
            cropped = image.crop((x, y, x + width, y + height))
            buffer = io.BytesIO()
            cropped.save(buffer, format="PNG")
            data = buffer.getvalue()
        final_width, final_height, _ = validate_image_bytes(data)
        return RawCapture(
            image_bytes=data,
            image_format="PNG",
            width=final_width,
            height=final_height,
            source_kind="screen_region",
            method=f"x11-{label}-tk-region",
            display_backend=self._display_backend,
            region=(x, y, width, height),
            captured_at=datetime.now(UTC),
        )

    def capture_region(self) -> RawCapture | None:
        if self._wayland_region_method() is not None:
            return self._select_region_wayland()
        if self._x11_region_tool_method() is not None:
            return self._select_region_x11_tool()
        if self._x11_tk_region_method() is not None:
            return self._select_region_x11_tk()
        raise CaptureError(
            "Region selection is unavailable. Install grim/slurp (Wayland) or a supported "
            "X11 screenshot tool, or use Import image."
        )
