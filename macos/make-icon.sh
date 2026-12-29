#!/bin/bash
# Render the original SVG at every macOS scale. Requires librsvg and Python 3.
set -euo pipefail
cd "$(dirname "$0")"
python3 - <<'PY'
import struct, subprocess, pathlib
def block(name, data):
    return name.encode('ascii') + struct.pack('>I',len(data)+8) + data
sizes = [('icp4',16),('icp5',32),('icp6',64),('ic07',128),('ic08',256),
         ('ic09',512),('ic10',1024),('ic11',32),('ic12',64),('ic13',256),('ic14',512)]
parts = [block(code, subprocess.check_output(['rsvg-convert','-w',str(n),'-h',str(n),'Icon.svg']))
         for code,n in sizes]
toc = block('TOC ',b''.join(p[:8] for p in parts))
pathlib.Path('PrivateClipboard.icns').write_bytes(block('icns',toc+b''.join(parts)))
PY
