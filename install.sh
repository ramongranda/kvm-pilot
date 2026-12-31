#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release
install -Dm755 target/release/kvm-pilot "$HOME/.local/bin/kvm-pilot"
install -Dm644 assets/io.github.ramongranda.KvmPilot.svg "$HOME/.local/share/icons/hicolor/scalable/apps/io.github.ramongranda.KvmPilot.svg"
icon="$HOME/.local/share/icons/hicolor/256x256/apps/io.github.ramongranda.KvmPilot.png"
install -Dm644 assets/io.github.ramongranda.KvmPilot.png "$icon"
mkdir -p "$HOME/.local/share/applications" "$HOME/.config/kvm-pilot"
cat > "$HOME/.local/share/applications/io.github.ramongranda.KvmPilot.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=KVM Pilot
Exec=env GSK_RENDERER=cairo GST_PLUGIN_FEATURE_RANK=avdec_h264:MAX,vah264dec:NONE,nvh264dec:NONE "$HOME/.local/bin/kvm-pilot"
Icon=$icon
StartupWMClass=kvm-pilot
Categories=Network;RemoteAccess;
DESKTOP
