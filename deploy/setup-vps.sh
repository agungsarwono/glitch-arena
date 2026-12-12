#!/usr/bin/env bash
set -euo pipefail

# One-time setup script for Ubuntu/Debian VPS (1 vCPU / 1 GB RAM)
# Usage on VPS:
#   curl -fsSL https://raw.githubusercontent.com/agungsarwono/glitch-arena/main/deploy/setup-vps.sh | sudo bash

echo "==> 1. Adding 2 GB swap file (if not present)..."
if ! swapon --show | grep -q '/swapfile'; then
  fallocate -l 2G /swapfile || dd if=/dev/zero of=/swapfile bs=1M count=2048
  chmod 600 /swapfile
  mkswap /swapfile
  swapon /swapfile
  if ! grep -q '/swapfile' /etc/fstab; then
    echo '/swapfile none swap sw 0 0' >> /etc/fstab
  fi
fi

echo "==> 2. Installing Caddy reverse proxy..."
apt-get update -y
apt-get install -y debian-keyring debian-archive-keyring apt-transport-https curl gnupg
if ! command -v caddy >/dev/null 2>&1; then
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' | tee /etc/apt/sources.list.d/caddy-stable.list >/dev/null
  apt-get update -y
  apt-get install -y caddy
fi

echo "==> 3. Creating /opt/glitch-arena directory..."
mkdir -p /opt/glitch-arena/client/dist
if [ -n "${SUDO_USER:-}" ]; then
  chown -R "${SUDO_USER}:${SUDO_USER}" /opt/glitch-arena
fi

echo "==> 4. Installing systemd service & Caddyfile..."
curl -fsSL https://raw.githubusercontent.com/agungsarwono/glitch-arena/main/deploy/glitch-arena.service \
  -o /etc/systemd/system/glitch-arena.service
curl -fsSL https://raw.githubusercontent.com/agungsarwono/glitch-arena/main/deploy/Caddyfile \
  -o /etc/caddy/Caddyfile

systemctl daemon-reload
systemctl enable glitch-arena
systemctl enable --now caddy
systemctl reload caddy || systemctl restart caddy

if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then
  echo "==> 5. Opening HTTP/HTTPS ports in UFW..."
  ufw allow 22/tcp
  ufw allow 80/tcp
  ufw allow 443/tcp
fi

echo ""
echo "Setup complete! Next steps:"
echo "  1. Ensure Cloudflare DNS A record for just4fun.my.id points to this VPS IP (Proxied ON)."
echo "  2. Set GitHub Secrets (VPS_HOST, VPS_USER, VPS_SSH_KEY) and run the GitHub Actions workflow."
echo "  3. Check status with: systemctl status glitch-arena && journalctl -u glitch-arena -f"
