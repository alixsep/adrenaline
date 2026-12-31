# Puts everything but the menu entry's own path below a prefix such as /usr.
install_files() {
    install -Dm755 "$1" "$2/bin/adrenaline"
    install -Dm644 packaging/linux/adrenaline.desktop "$2/share/applications/adrenaline.desktop"
    install -Dm644 packaging/linux/io.github.alixsep.adrenaline.metainfo.xml \
        "$2/share/metainfo/io.github.alixsep.adrenaline.metainfo.xml"
    icons="$2/share/icons/hicolor"
    install -Dm644 assets/adrenaline.svg "$icons/scalable/apps/adrenaline.svg"
    for size in 16x16 22x22 24x24 32x32; do
        install -Dm644 assets/adrenaline-small.svg "$icons/$size/apps/adrenaline.svg"
    done
    install -Dm644 assets/adrenaline-symbolic.svg "$icons/symbolic/apps/adrenaline-symbolic.svg"
}
