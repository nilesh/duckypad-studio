# App icon (DPS-102)

`AppIcon.svg` is design option C2 (Screen over keypad) from the design canvas.
`AppIcon-macos.svg` places it on the 824 px tile of the 1024 px macOS icon grid.
`AppIcon.iconset/` holds the PNGs rendered from it with
`rsvg-convert -w N -h N AppIcon-macos.svg`; `scripts/bundle-app.sh` turns them
into `AppIcon.icns` with `iconutil` on macOS.
