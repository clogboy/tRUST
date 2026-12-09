# winget package (Windows)

Templates for a [winget](https://learn.microsoft.com/windows/package-manager/)
manifest. Like the pacman package, it takes what it can from the official source at
install time instead of shipping it:

| Needed by Equis | Source |
|---|---|
| Visual C++ runtime (SpiderMonkey is C++) | `Microsoft.VCRedist.2015+.x64`, a winget dependency |
| Direct3D 12, DirectWrite, system fonts | Windows itself |
| ANGLE (`libEGL.dll`, `libGLESv2.dll`) | In our zip: there is no official standalone package |

Audio/video (GStreamer) is not in Windows builds yet: Servo 0.7 loads GStreamer's
plugins from the exe's own folder and exits if that fails, so a system-wide
GStreamer cannot be used.

## Release flow

1. Push a tag `vX.Y.Z` (matching the workspace version). CI builds, then the
   `release` job creates a GitHub Release with the Windows zip, the Linux build, the
   pacman package and these manifests filled in (version, URL, SHA256).
2. Test on Windows: download the three filled-in `.yaml` files into one folder and
   run `winget settings --enable LocalManifestFiles` (once, as admin), then
   `winget install --manifest <folder>`.
3. Submitting to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs)
   (a pull request there, e.g. with `wingetcreate submit`) is a manual decision.

The identifier is `clogboy.Equis`; the command is `equis`.
