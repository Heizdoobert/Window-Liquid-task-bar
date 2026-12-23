# Test bed: GNOME Shell 50 (Ubuntu 26.04) running headless in an unprivileged container.
FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      gnome-shell ubuntu-session gnome-shell-ubuntu-extensions yaru-theme-gnome-shell \
      dbus dbus-daemon dconf-gsettings-backend dconf-cli libglib2.0-bin \
      libegl-mesa0 libgl1-mesa-dri libgles2 fonts-ubuntu \
      pulseaudio pulseaudio-utils python3-dbusmock python3-gi libcap2-bin \
 && rm -rf /var/lib/apt/lists/*
# A file capability on gnome-shell makes exec fail under Docker's default set.
RUN setcap -r /usr/bin/gnome-shell 2>/dev/null || true
RUN dbus-uuidgen --ensure=/etc/machine-id \
 && useradd -m -s /bin/bash tester
USER tester
WORKDIR /home/tester
CMD ["sleep", "infinity"]
