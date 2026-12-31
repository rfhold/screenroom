FROM archlinux:base-devel
RUN pacman -Syu --noconfirm --needed cmake desktop-file-utils git gstreamer gtk4 just libadwaita rust \
    && pacman -Scc --noconfirm \
    && useradd -m builder
