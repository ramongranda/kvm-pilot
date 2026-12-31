#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release
install -Dm755 target/release/kvm-pilot "$HOME/.local/bin/kvm-pilot"
mkdir -p "$HOME/.local/share/applications" "$HOME/.config/kvm-pilot"
cat > "$HOME/.local/share/applications/io.github.ramongranda.KvmPilot.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=KVM Pilot
Exec=env GSK_RENDERER=cairo GST_PLUGIN_FEATURE_RANK=avdec_h264:MAX,vah264dec:NONE,nvh264dec:NONE "$HOME/.local/bin/kvm-pilot"
Icon=computer
Categories=Network;RemoteAccess;
DESKTOP
