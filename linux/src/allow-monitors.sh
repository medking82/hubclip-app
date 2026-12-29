set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
umask 022

if [ ! -d /sys/class/i2c-dev ]; then
    modprobe i2c-dev
    printf '%s\n' i2c-dev > /etc/modules-load.d/hubclip-i2c-dev.conf
fi

rule=/etc/udev/rules.d/60-hubclip-monitors.rules
temp=$(mktemp "$rule.XXXXXX")
trap 'rm -f "$temp"' EXIT
cat > "$temp" <<'RULE'
# HubClip monitor access
SUBSYSTEM=="i2c-dev", KERNEL=="i2c-[0-9]*", ATTRS{class}=="0x03*", TAG+="uaccess"
RULE
chmod 0644 "$temp"
mv -f "$temp" "$rule"
udevadm control --reload
udevadm trigger --subsystem-match=i2c-dev --action=change
udevadm settle --timeout=10
