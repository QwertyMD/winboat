# WinBoat Setup Guide (Linux + NVIDIA Laptop VFIO)

WinBoat runs Windows natively via **QEMU/KVM** (OVMF UEFI + TPM 2.0) and **FreeRDP 3**, with **NVIDIA GPU passthrough** via `supergfxctl`.

---

## Step 1: BIOS & Kernel IOMMU (One-Time)

1. In your laptop BIOS/UEFI, make sure these are **Enabled**:
   - **Virtualization** (`Intel VT-x` / `AMD-V`)
   - **IOMMU** (`Intel VT-d` / `AMD-Vi`)
   - **Graphics Mode**: set to **Hybrid / Switchable** (do **not** set to dGPU-only)
2. Boot Linux and check if IOMMU is active:
   ```bash
   ls /sys/kernel/iommu_groups
   ```
   - If it prints numbers (`0 1 2 ...`), IOMMU is already active. Move to Step 2.
   - If it is empty or missing, add `intel_iommu=on iommu=pt` (Intel) or `amd_iommu=on iommu=pt` (AMD) to your bootloader kernel parameters, regenerate your bootloader config, and reboot.

---

## Step 2: Install WinBoat + Runtime Packages + VFIO Rules

Run the precompiled binary installer (no Rust/Node/compilation required):

```bash
curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/install.sh | bash -s -- --deps --nvidia
```

What this does automatically:
- Downloads the precompiled `winboat` binary to `~/.local/share/winboat` and links `~/.local/bin/winboat`
- Installs desktop icon + app launcher entry
- (`--deps` on Arch/CachyOS) Installs `webkit2gtk-4.1`, `gtk3`, `libsoup3`, `qemu-desktop`, `edk2-ovmf`, `swtpm`, `freerdp`, `pciutils`, `usbutils`, and adds you to the `kvm` group
- (`--nvidia`) Creates `/etc/udev/rules.d/99-winboat-vfio.rules`, `/etc/security/limits.d/99-winboat-memlock.conf`, and `/etc/supergfxd.conf` (if missing)

Optional runtime tools:
```bash
sudo pacman -S --needed samba tigervnc
```
- `samba`: needed if you enable Shared Folder in WinBoat
- `tigervnc`: gives you a local VNC viewer (`vncviewer`) for the **Open VNC Console** button

If `winboat` is not found in your terminal, add `~/.local/bin` to your `PATH`:
```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
```

*(Binary-only install without `--deps` / `--nvidia`: `curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/install.sh | bash`)*

---

## Step 3: Install & Enable `supergfxctl`

1. Install `supergfxctl` (Arch/CachyOS AUR):
   ```bash
   paru -S supergfxctl
   ```
   *(or `yay -S supergfxctl`)*
2. Check `/etc/supergfxd.conf`. On **Lenovo / non-ASUS** laptops, ensure `"vfio_enable": true` and `"hotplug_type": "Std"` (on ASUS laptops use `"hotplug_type": "Asus"`):
   ```json
   {
     "mode": "Hybrid",
     "vfio_enable": true,
     "vfio_save": true,
     "always_reboot": false,
     "no_logind": false,
     "logout_timeout_s": 180,
     "hotplug_type": "Std"
   }
   ```
3. Enable and start the daemon:
   ```bash
   sudo systemctl enable --now supergfxd
   ```

---

## Step 4: Switch to `Integrated` Mode & Re-Login (One-Time)

1. Run:
   ```bash
   supergfxctl -m Integrated
   ```
2. **Log out of your desktop session and log back in** (or reboot once). This releases the NVIDIA card from the host compositor and activates your `kvm` group + unlimited `memlock`.
3. Verify all three checks pass:
   ```bash
   supergfxctl -g   # should print: Integrated
   ulimit -l        # should print: unlimited
   groups           # should include: kvm
   ```

From now on, WinBoat switches `Integrated` <-> `Vfio` automatically when starting/stopping the VM — **no logout or reboot needed**.

---

## Step 5: Create Your Windows VM

1. Launch **WinBoat** from your app menu or run `winboat`.
2. Complete the setup wizard:
   - Pick your **Windows 11 ISO** (and optional **VirtIO driver ISO** for faster disk/network).
   - Choose install folder, username, password, CPU cores, RAM, and disk size.
3. Click **Install** and wait for **Guest API - Online**. You can click **Open VNC Console** anytime to watch Windows setup.

---

## Step 6: Enable NVIDIA GPU Passthrough

1. Open WinBoat -> **Configuration** -> **GPU Passthrough (NVIDIA VFIO + supergfxctl)**:
   - Turn ON **Enable GPU Passthrough** (your RTX dGPU should already be selected).
   - Keep ON: **Auto-Switch to VFIO on VM Start**, **Hide KVM / Spoof Hyper-V Vendor ID**, and **Inject ACPI Battery SSDT**.
   - Keep OFF for now: **Disable Virtual VGA When GPU Active**.
   - Click **Save Config**, then **Start** / **Restart** the VM on **Home**.
2. Inside Windows (via **Windows Desktop** or VNC Console), install the official **NVIDIA GeForce driver** for your laptop GPU and reboot the VM.
3. Hardware-accelerated RDP (`bEnumerateHWBeforeSW`, `AVCHardwareEncodePreferred`, `AVC444ModePreferred`) is already pre-configured. Verify GPU usage inside Windows via **Task Manager -> Performance -> GPU**.
4. **If NVIDIA driver shows Error 43 or no display head**:
   - For headless mobile GPUs that require an active monitor head, install a Windows Virtual Display Driver (`Virtual-Display-Driver` or `IddSampleDriver`) inside the guest.
   - If Error 43 persists, enable **Hide CPUID Hypervisor Bit** in WinBoat GPU settings (or attach a dumped vBIOS `.rom`).

---

## Uninstall (Complete Cleanup)

Removes WinBoat, binary, desktop entry, icons, configs, caches, logs, and your Windows VM:

```bash
curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash
```

- Keep your Windows VM disk while removing everything else:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash -s -- --keep-vm
  ```
- Also remove system `/etc` VFIO/memlock rules:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash -s -- --purge-system
  ```
