# Panduan Deploy Glitch Arena ke VPS (`just4fun.my.id` + Cloudflare)

Arsitektur produksi untuk VPS **1 vCPU / 1 GB RAM**:
- **Build dilakukan di GitHub Actions** (bukan di VPS 1 GB RAM agar tidak OOM).
- **Caddy** melayani HTTPS & meneruskan HTTP + WebSocket (`wss://just4fun.my.id/ws`) ke server Rust (`127.0.0.1:3000`).
- **systemd** menjaga server Rust selalu menyala (`Restart=always`, batas aman `MemoryMax=512M`).
- **Cloudflare Proxy** menyediakan CDN cache untuk aset WASM/spritesheet & proteksi DDoS gratis.

---

## Langkah 1 — Pengaturan Cloudflare (`just4fun.my.id`)

1. Buka dashboard **Cloudflare → DNS → Records**:
   - Tambahkan **A Record**:
     - **Name**: `@` (untuk `just4fun.my.id`)
     - **IPv4 address**: IP publik VPS Anda (lihat di panel KVM Rumahweb)
     - **Proxy status**: **Proxied** (awan oranye ON)
   - Pastikan **CNAME `www`** mengarah ke `just4fun.my.id` (Proxied ON).
2. Buka menu **SSL/TLS → Overview**:
   - Pilih mode **Full (Strict)** (Caddy akan otomatis membuat sertifikat HTTPS Let's Encrypt).
   - *Catatan*: Jika saat pertama kali Caddy menerbitkan sertifikat SSL ada kendala karena Cloudflare Proxy, ubah sementara A Record ke **DNS Only** (awan abu-abu) selama 1 menit sampai `https://just4fun.my.id` aktif, lalu nyalakan lagi **Proxied** (awan oranye).
3. Buka menu **Network**:
   - Pastikan **WebSockets** dalam kondisi **ON**.

---

## Langkah 2 — Setup Awal VPS (Hanya 1 Kali)

Login ke VPS Anda lewat SSH dari PowerShell:
```powershell
ssh root@IP_VPS_ANDA
```

Jalankan script setup otomatis (membuat swap 2 GB, memasang Caddy, memasang `systemd` service & `Caddyfile`):
```bash
curl -fsSL https://raw.githubusercontent.com/agungsarwono/glitch-arena/main/deploy/setup-vps.sh | sudo bash
```

Buat SSH key khusus untuk auto-deploy dari GitHub Actions (di dalam VPS):
```bash
ssh-keygen -t ed25519 -f ~/.ssh/github_deploy -N ""
cat ~/.ssh/github_deploy.pub >> ~/.ssh/authorized_keys
cat ~/.ssh/github_deploy
```
Salin seluruh isi private key (`-----BEGIN OPENSSH PRIVATE KEY-----` sampai `-----END OPENSSH PRIVATE KEY-----`).

---

## Langkah 3 — Aktifkan Auto-Deploy di GitHub Actions

1. Buka repo GitHub Anda: **https://github.com/agungsarwono/glitch-arena**
2. Masuk ke **Settings → Secrets and variables → Actions → New repository secret**, lalu tambahkan:
   - `VPS_HOST` : IP publik VPS Anda (atau `vps.just4fun.my.id` jika DNS-only)
   - `VPS_USER` : `root` (atau user sudo VPS Anda)
   - `VPS_SSH_KEY` : isi private key dari Langkah 2
   - *(Opsional)* `VPS_PORT` : port SSH jika bukan `22`
3. Buka tab **Actions → Build & Deploy Glitch Arena → Run workflow** (atau cukup lakukan `git push origin main` dari PC Anda).

GitHub Actions akan otomatis:
1. Menjalankan `cargo test -p shared`
2. Mem-build `client` WASM release (`trunk build --release`)
3. Mem-build binary Linux `server` (`cargo build --release -p server`)
4. Mengunggah bundle ke `/opt/glitch-arena` dan menjalankan `systemctl restart glitch-arena`

---

## Langkah 4 — Verifikasi & Monitoring di VPS

Setelah workflow GitHub Actions hijau, buka **`https://just4fun.my.id`** di browser Anda!

Perintah berguna di VPS:
```bash
# Cek status server game & Caddy
systemctl status glitch-arena
systemctl status caddy

# Lihat log real-time pemain masuk/keluar
journalctl -u glitch-arena -f

# Cek pemakaian RAM (biasanya ~15-40 MB untuk server Rust + ~15 MB Caddy)
free -h
```

---

## Cara Update Game di Masa Depan

Setiap kali Anda mengubah kode di `d:\webgame`:
```powershell
git add .
git commit -m "Update gameplay / stage baru"
git push origin main
```
Dalam ~1–2 menit, versi terbaru akan otomatis live di `https://just4fun.my.id`!
