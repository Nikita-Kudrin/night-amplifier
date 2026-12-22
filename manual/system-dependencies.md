# System Dependencies

Night Amplifier is a single binary that runs as-is (simulator, stacking, streaming). Everything listed below is optional, enables extra hardware, and must be installed on the system separately.

| For                                  | Linux                                                          | Windows                         | macOS          |
|--------------------------------------|----------------------------------------------------------------|---------------------------------|----------------|
| A camera brand                       | Its SDK + udev rules ([Camera SDKs](#camera-sdks))              | Its SDK / driver                | Its SDK        |
| AI denoising on a GPU *(Pro)*        | A Vulkan driver ([GPU](#gpu-dedicated-or-integrated))           | The graphics driver             | Nothing        |
| AI denoising on an NPU *(Pro)*       | The NPU's runtime and driver ([NPU](#npu))                      | Intel NPU: OpenVINO + driver    | Nothing        |
| AI denoising on the CPU *(Pro)*      | Nothing                                                        | Nothing                         | Nothing        |

## "Illegal instruction" / "compiled for a newer CPU"

The build targets a newer CPU. Use the x64 release (`x86-64-v3`, any AVX2 CPU) or build with
`./scripts/build-dist.sh --target-cpu x86-64-v3`.

## Camera SDKs

Install only the SDKs for the brands you use. Each is a default Cargo feature (`playerone`, `zwo`, `qhy`, `touptek`, `svbony`, `indi`).

| Provider   | SDK Required                                                         | Supported                                                 |
|------------|----------------------------------------------------------------------|-----------------------------------------------------------|
| Player One | [Player One SDK](https://player-one-astronomy.com/service/software/) | ✅                                                        |
| ZWO (ASI)  | [ZWO ASI SDK](https://astronomy-imaging-camera.com/software-drivers) | Testing                                                   |
| ToupTek    | [ToupTek SDK](http://www.touptek.com/download/)                      | Testing                                                   |
| QHYCCD     | [QHYCCD SDK](https://www.qhyccd.com/download/)                       | Testing                                                   |
| SVBony     | [SVBony SDK](https://www.svbony.com/downloads)                       | Testing                                                   |
| INDI       | [INDI server](https://indilib.org/download.html)                     | Testing                                                   |
| Simulated  | Loads PNG/TIFF/FITS/SER from directories                             | ✅                                                        |

### Linux setup

Install the udev rules and the library, then **replug the camera**. Check with `ldconfig -p | grep <library>`. Prerequisites:

```bash
sudo apt-get install libusb-1.0-0 libclang-dev   # Debian/Ubuntu/Raspberry Pi OS
sudo dnf install libusb-1.0 clang-devel          # Fedora
sudo pacman -S libusb clang                      # Arch Linux/Manjaro
```

**Player One** (from the extracted SDK):

```bash
sudo install 99-player_one_astronomy.rules /lib/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger
sudo cp libPlayerOneCamera.so /usr/local/lib/ && sudo ldconfig
```

**ZWO**:

```bash
sudo install lib/asi.rules /lib/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger
sudo cp include/ASICamera2.h /usr/local/include/                   # header, required for building
sudo cp lib/x64/libASICamera2.so /usr/local/lib/ && sudo ldconfig  # ARM (Raspberry Pi): lib/armv8/libASICamera2.so
```

**QHY**:

```bash
sudo install sdk/linux/mac/rules/85-qhyccd.rules /lib/udev/rules.d/ && sudo udevadm control --reload-rules && sudo udevadm trigger
sudo cp sdk/linux/mac/lib/libqhyccd.so* /usr/local/lib/ && sudo ldconfig
```

**ToupTek**: copy `libtoupcam.so` (from the vendor SDK or the
[INDIGO repository](https://github.com/indigo-astronomy/indigo/tree/master/indigo_drivers/ccd_touptek/bin_externals/libtoupcam))
to `/usr/local/lib/`, add udev rules, then replug.

**SVBony**: copy `libSVBony.so` to `/usr/local/lib/`, add udev rules, then replug.

**INDI**: nothing on the machine running Night Amplifier; the camera's driver runs under an INDI server, here or
on the network. The INDI integration tests (`tests/indi_simulator.rs`) start `indiserver` and its simulators
themselves: `sudo apt install indi-bin` (Ubuntu ships libindi 1.9; `ppa:mutlaqja/ppa` has the current one), or set
`NA_INDISERVER` to an `indiserver` whose drivers sit beside it.

## AI denoising compute units (Pro)

The CPU always works. GPUs and NPUs are optional speed-ups, benchmarked on first start; choose under **Settings → Advanced → AI compute**. Results are cached in `ai_compute.json`.

### GPU (dedicated or integrated)

- **Linux, Intel/AMD**: `sudo apt install libvulkan1 mesa-vulkan-drivers`.
- **Linux, NVIDIA**: the proprietary driver (`nouveau` needs Mesa ≥ 24.1).
- **Raspberry Pi 5**: same packages as Intel/AMD. The GPU is slower than the CPU, so **CPU** may be the better choice.
- **RK3588 (Orange Pi 5, …)**: Panthor driver (Linux ≥ 6.10) and Mesa ≥ 25.0, e.g. Armbian.
- **Windows / macOS**: nothing beyond the graphics driver.

Check with `vulkaninfo --summary`.

### NPU

- **Rockchip RK3588/RK3576**: the `rknpu` driver and `librknnrt.so` ≥ 2.3.2 in `/usr/lib`
  (from [rknn-toolkit2](https://github.com/airockchip/rknn-toolkit2)). Orange Pi images include both.
- **Intel NPU** (Core Ultra): the [NPU driver](https://github.com/intel/linux-npu-driver) and
  [OpenVINO](https://docs.openvino.ai/) ≥ 2025. Override the library path with `NIGHT_AMPLIFIER_OPENVINO_LIB`
  (Windows: `INTEL_OPENVINO_DIR`).
- **Hailo**: not usable yet (no model is shipped).
- **Apple Neural Engine**: nothing to install.
- **AMD Ryzen AI, Snapdragon**: not supported; their GPUs are used.
