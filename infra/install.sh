#!/bin/sh
# Installs Spantry on this machine, or upgrades it. See README.md beside this file.
# Usage, as root: install.sh <spantry binary>
set -eu
# A shell opened from the host can lack the system directories.
PATH=$PATH:/usr/sbin:/sbin

binary=${1:?usage: install.sh <spantry binary>}
here=$(cd "$(dirname "$0")" && pwd)

if [ ! -e /usr/share/zoneinfo/Europe/Stockholm ]; then
    echo "install.sh: install tzdata first; without it Spantry's dates are in UTC" >&2
    exit 1
fi
"$binary" --version

if ! id spantry >/dev/null 2>&1; then
    useradd --system --home-dir /var/lib/spantry --no-create-home --shell /usr/sbin/nologin spantry
fi
install -d -o spantry -g spantry -m 0700 /var/backups/spantry
install -d -m 0755 /etc/spantry

# The installed version makes the backup, before the new one changes the database.
if [ -e /var/lib/spantry/spantry.db ]; then
    systemctl start spantry-backup.service
fi

install -m 0755 "$binary" /usr/local/bin/spantry.new
mv /usr/local/bin/spantry.new /usr/local/bin/spantry
install -m 0755 "$here/spantry-admin" /usr/local/bin/spantry-admin
install -m 0644 "$here/spantry.service" "$here/spantry-backup.service" \
    "$here/spantry-backup.timer" /etc/systemd/system/
systemctl daemon-reload
systemctl enable --quiet spantry.service
systemctl restart spantry.service
systemctl enable --quiet --now spantry-backup.timer

tries=0
until curl -fs http://127.0.0.1:7878/health; do
    tries=$((tries + 1))
    if [ "$tries" -ge 60 ]; then
        echo "install.sh: Spantry does not answer; see journalctl -u spantry" >&2
        exit 1
    fi
    sleep 1
done
echo
