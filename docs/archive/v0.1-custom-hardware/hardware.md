# DACOS: Hardware Design Notes

Draft v0.1 · 2026-11-10 · Part of the [DACOS PRD](PRD.md)

> Every part named here is a **candidate**. Before committing, check its datasheet, availability, minimum order quantity and licensing. Numbers marked *(target)* or *(budget)* are design goals, not measurements.

**Recommended production stack:** NXP i.MX 8ULP; ESS ES9039Q2M with OPA1622 amps and dual low-jitter clocks; 6.13" E Ink Kaleido 3 with on-cell touch and front light; QCC5181-class Bluetooth audio module plus a Wi-Fi 6/BT combo chip; about 15 Wh battery. Prototyping starts on an RK3566 e-ink dev kit, while the 8ULP is evaluated in parallel.

---

## 1. Block diagram

```mermaid
flowchart TB
    BAT["Li-ion 1S ≈ 4000 mAh (≈15 Wh)"] --> CHG["USB-C PD controller + charger + fuel gauge"]
    CHG --> PMIC["SoC PMIC"]
    CHG --> ALDO["Ultra-low-noise LDOs<br/>(analog island)"]
    CHG --> EPDPMIC["EPD PMIC<br/>(panel high-voltage rails)"]

    subgraph SOC["Application processor: NXP i.MX 8ULP"]
        A35["2× Cortex-A35<br/>Linux + Rust userspace"]
        M33["Cortex-M33<br/>always-on: buttons, power"]
        DSP["Fusion + HiFi4 DSPs<br/>low-power audio / ML"]
        EPDC["EPDC<br/>e-ink controller"]
        SAI["SAI (I2S/TDM)"]
        USB["USB 2.0 OTG ×2"]
        SDHC["uSDHC ×3"]
    end
    PMIC --> SOC

    OSC["Low-phase-noise XOs<br/>45.1584 / 49.152 MHz"] -->|MCLK| SAI
    OSC -->|MCLK| DAC
    SAI -->|I2S| DAC["ESS ES9039Q2M DAC"]
    ALDO --> DAC
    ALDO --> AMP
    DAC --> AMP["4× OPA1622<br/>balanced headphone amp"]
    AMP --> J44["4.4 mm balanced"]
    AMP --> J35["3.5 mm SE / line out"]

    EPDC --> PANEL["E Ink Kaleido 3, 6.13″<br/>on-cell touch + front light"]
    EPDPMIC --> PANEL
    PANEL -->|I2C touch| A35

    BTN["Buttons + volume encoder<br/>+ hold slider"] --> M33

    SDHC --> EMMC["eMMC 32 GB"]
    SDHC --> SD["microSD UHS-I"]
    SDHC -->|SDIO + UART| WIFI["Wi-Fi 6 + BT combo"]
    USB --> QCC["QCC5181-class<br/>BT audio module"]
    USB --> USBC["USB-C<br/>DAC mode / digital out / charge"]
```

---

## 2. Application processor

**Requirements.** The processor must run Linux, because GPUI needs `std`, a GPU or CPU rasteriser and a windowing layer we write ourselves. It also needs:

- I2S/TDM that can take an external MCLK
- an on-chip e-ink controller, ideally
- very low idle power
- 2× USB (USB-C plus the BT module)
- 3× SD/MMC hosts (eMMC, microSD, Wi-Fi)
- long-term availability

| | **NXP i.MX 8ULP** | **Rockchip RK3566** | NXP i.MX 93 | MCU (ESP32-P4, STM32H7…) |
|---|---|---|---|---|
| CPU | 2× Cortex-A35 (up to 800 MHz) + Cortex-M33 | 4× Cortex-A55 (~1.8 GHz) | 2× Cortex-A55 + M33 + NPU | 1–2 MCU cores |
| E-ink controller | **EPDC on-chip** (some part numbers lack it, so order the right variant) | **EBC on-chip**, proven in PineNote | None (needs an external timing controller) | None |
| Low-power audio | **Fusion DSP + HiFi4 DSP** | No | M33 only | n/a |
| GPU | 3D GPU: GLES 3.1, Vulkan 1.1 (vendor driver) | Mali-G52 (Mesa Panfrost / PanVK) | 2D only | None |
| Always-on domain for buttons | **Yes (M33)** | No (needs an external MCU) | Yes (M33) | n/a |
| Linux | NXP BSP, good mainline support | Good mainline; EBC driver out of tree | Good | n/a |
| Verdict | **Production target**, pending gate G1 | **Prototype platform** and fallback | Possible with CPU rendering + external TCON; not preferred | Rejected: no GPUI, no hi-res BT stack. Used only as a co-processor pattern. |

**Why the 8ULP is the target.** The audio DSP lets most playback happen while the A35 cores sleep. The M33 handles buttons and power with the main CPU asleep, which is exactly FR-BTN-2. The e-ink controller is integrated. NXP parts also have long availability guarantees.

**Why we prototype on RK3566.** The fastest path to "GPUI pixels on real e-ink" is a board where that pipeline already works. The PineNote, with RK3566, a 10.3" panel and Samuel Holland's `rockchip-ebc` DRM driver, is the reference.

**Gate G1 checklist**

- [ ] The 8ULP EPDC drives a 1648×824 Kaleido 3 panel with vendor waveforms and temperature compensation.
- [ ] GPUI renders through wgpu (Vulkan or GLES) or the CPU path, with a page turn in ≤ 400 ms end to end.
- [ ] Measured playback power fits the budget in §8.
- [ ] Linux suspend/resume is reliable; the M33 wakes the A35 on a button press in ≤ 1 s.

**Memory:** 1–2 GB LPDDR4X (check the SoC's maximum supported configuration).

---

## 3. Audio chain

### 3.1 DAC

| Part | Role | Why | Trade-offs |
|---|---|---|---|
| **ESS ES9039Q2M** (recommended) | 2-channel 32-bit DAC | ESS's current 2-channel chip for portable players and headphone amps. Differential outputs suit balanced. 32-bit hardware volume. Already in many 2025–26 portable DACs. | Needs an external I/V stage and amp. Full documentation is under NDA from ESS. |
| 2× ES9039Q2M in mono mode | One chip per channel | More dynamic range | More area and power. Worth it only if single-chip measurements fall short. |
| AKM AK4493SEQ | 2-channel 32-bit DAC | Alternative sound and voicing; second source | Similar external parts |
| Cirrus Logic CS43131 ×2 | DAC + integrated headphone amp | Smallest and lowest power (a "compact" variant) | Less drive power for full-size headphones |

### 3.2 Headphone amplifier

- **TI OPA1622** ×4: two per channel, so balanced output is a true differential drive. It is built for headphones (low noise, low distortion at high output current) and has low quiescent current.
- The I/V and filter stage sits between the DAC and the amp (op-amp I/V if the DAC is in current mode).
- **Gain**: low and high gain, switched in the feedback network with a low-distortion analog switch.
- **Protection and pop control**: a DC servo or offset trim, plus MOSFET output muting driven by `dacos-audiod`. The DAC soft-mutes before every format change.

### 3.3 Clocks

- Two low-phase-noise crystal oscillators: **45.1584 MHz** (44.1 kHz family) and **49.152 MHz** (48 kHz family). A GPIO from `dacos-audiod` selects one per track.
- The XO is the **timing master**. MCLK feeds both the DAC and the SoC's SAI, and the SAI derives BCLK and LRCLK from the external MCLK, never from an SoC PLL.
- Keep traces short, clocks on the analog side of the board, and the unused XO powered down.

### 3.4 Analog power

- An analog island fed by ultra-low-noise LDOs (ADI LT3045 / LT3094 or TI TPS7A-series for ± rails). DAC AVCC gets its own LDO.
- Amp rails at about ±5 V come from a low-noise switcher, followed by an LDO post-regulator. Switching frequency is > 1 MHz, synchronised, and kept far from the audio band.
- Star ground, a solid ground plane on a 6-layer board, and a shield can over the DAC and amp.
- The e-ink high-voltage PMIC (see §4.2) is physically and electrically separated from this island.

### 3.5 Outputs

| Output | Connector | Notes |
|---|---|---|
| Balanced headphone | 4.4 mm (Pentaconn) | Primary high-performance output |
| Single-ended headphone / line out | 3.5 mm TRS | Line-out mode bypasses volume at a fixed level |
| USB DAC mode | USB-C (device role) | UAC2 gadget, bit-perfect from phone or PC |
| USB digital out | USB-C (host role) | To an external DAC |
| Jack detect | Both jacks | Auto-pause on unplug; picks the gain profile |

---

## 4. Display, touch and light

### 4.1 Panel technology

| Technology | Colour | Refresh | Sizes found | Fit for DACOS |
|---|---|---|---|---|
| **E Ink Kaleido 3** (recommended) | 4096 colours, 16 greys; 300 ppi greyscale / 150 ppi colour | Greyscale-panel speed (a colour filter array over Carta ink) | **6.13" 1648×824 in the Boox Palma 2 Pro**; E Ink also lists 6", 7.8", 10.3", 13.3" | **Best**: fast enough for UI, colour album art |
| E Ink Gallery 3 (ACeP, four pigments) | Richer colour | 350 ms greyscale; 500 ms fast colour; 750–1500 ms best colour | e-reader/tablet sizes | Too slow for interactive UI |
| E Ink Spectra 6 | 6 pigments | Multi-second | Signage | No |
| E Ink Carta 1300 (greyscale) | None | Fastest | Many small sizes | **Prototype B** (small greyscale variant) |

**Size note:** at 6.13" and a 2:1 aspect ratio, the device is phone-sized, about 160 × 82 mm. We did not find a Kaleido 3 panel smaller than about 6" in a shipping product. Small colour e-paper does exist (Spectra 6, ACeP and 3–4-colour label panels, about 1.5"–7"), but it takes seconds to refresh, so it can't run a UI. A pocket-sized player around 4" therefore means greyscale. Both variants are being prototyped; see §10 and [PRD §8.1](PRD.md#81-display-evaluation-two-prototypes).

### 4.2 Controller and panel power

- **Controller:** the on-chip EPDC (8ULP) or EBC (RK3566). Kaleido colour is produced by the image pipeline *before* the controller. To the controller, the panel is a 1648×824 greyscale panel, and the colour filter array does the rest.
- **Waveforms:** the panel vendor supplies them for each panel lot. Temperature compensation needs a temperature sensor near the panel.
- **EPD PMIC:** e.g. TI **TPS65185**, which generates the panel's high-voltage source and gate rails and VCOM. It is enabled **only during updates**, which is good for both power and analog noise.

### 4.3 Touch

- Kaleido 3 supports **on-cell capacitive touch**, connected to the SoC over I2C and exposed as a Linux multitouch evdev device.
- The palm/pocket rejection and the hold slider make sure nothing reacts in a pocket.

### 4.4 Front light

- E Ink **ComfortGaze**-style front light with warm and cold LEDs, a PWM LED driver, and an optional ambient light sensor.
- It is off by default in daylight and times out after an interaction.

---

## 5. Controls

| Position | Control | Default short / long press | Wired to |
|---|---|---|---|
| Right | **Volume wheel** (detented encoder with push) | Turn = volume ±0.5 dB per detent · push = mute | M33 GPIO (wake) |
| Right | **Play/Pause** | Play-pause / play Daily Mix 1 | M33 |
| Right | **Previous** | Previous / seek −10 s (hold repeats) | M33 |
| Right | **Next** | Next / seek +10 s | M33 |
| Left | **Power** | Screen wake-sleep / power menu · 10 s = hard off | M33 + PMIC |
| Left | **Hold slider** | Lock everything except the whitelist | M33 |
| Top | **Action** (assignable) | Like current track / "not for this mix" | M33 |

- The **M33 firmware** handles debounce, encoder decoding and press timing (short, long, double), even while Linux sleeps. It sends events to Linux over RPMsg, where they appear as an evdev device. It is written in `no_std` Rust; there is no existing 8ULP M33 HAL, so a small one is part of the work.
- On the RK3566 prototype, buttons connect to `gpio-keys` directly.
- All press-to-action mapping happens in software. See [Software §10](software-architecture.md#10-input-and-button-mapping).

---

## 6. Connectivity

### 6.1 Wi-Fi + Bluetooth combo (host)

Used for Wi-Fi (discovery, NTP, OTA, file transfer), BLE control, and the fallback Bluetooth audio path.

| Part | Wi-Fi | Bluetooth | Host interface | Notes |
|---|---|---|---|---|
| **Infineon AIROC CYW5551x** | Wi-Fi 6/6E | **BT/BLE 6.0**, LE Audio | SDIO/GSPI (Wi-Fi), UART/SDIO (BT) | Linux backports driver; closest match to "latest BT" |
| NXP IW612 | Wi-Fi 6 | BT 5.x, LE Audio | SDIO + UART | Natural partner for i.MX; tri-radio |
| NXP IW623 | Wi-Fi 6E 2×2 | LE Audio (isochronous channels) | PCIe/SDIO + UART | More capable than DACOS needs |
| Infineon CYW55573 (module: Ezurio Sona IF573) | Wi-Fi 6/6E | BT 5.3 per Infineon | SDIO + UART | Pre-certified module saves radio certification cost |

Use a **pre-certified module** where possible, because it cuts FCC/CE radio testing considerably.

### 6.2 Bluetooth audio: highest quality

"Highest Bluetooth protocol" has two parts: the **radio version** (BT 6.x) and the **audio codec**. The codec decides sound quality.

| Codec | Best quality | Lossless? | Can a Linux host stack encode it? | How DACOS gets it |
|---|---|---|---|---|
| **aptX Lossless** | CD quality (16-bit/44.1 kHz), bit-exact when the link allows | **Yes** (falls back to lossy when the link is weak) | No (proprietary Qualcomm encoder) | **QCC5181-class module** |
| **aptX Adaptive** | Up to 24/96 | No | No | QCC5181 module |
| **LDAC** | Up to 24/96 at 990 kbps | No | **Yes** (open-source encoder in PipeWire / BlueALSA) | Module or host stack |
| **LC3** (LE Audio) | Up to 48 kHz | No | Experimental (PipeWire; off by default) | Module (Air Link-class lists LC3) or host |
| LC3plus High Resolution | Up to 96 kHz | No | Vendor-specific extension only | Not targeted (few receivers) |
| aptX HD / AAC / SBC | 24/48 / – / – | No | Yes | Host stack |

**Recommended design: two paths.**

1. **Premium path:** an internal QCC5181-class transmitter module connected over USB (UAC) or I2S. The SoC sends PCM; the module handles pairing, codec negotiation (aptX Lossless, aptX Adaptive, LDAC, LC3), AVRCP and BT 6.0. Retail QCC5181 dongles (FiiO BT11, FiiO Air Link) prove the source role and the codec set. **Prototype this by plugging one into the dev kit's USB host.** For production, confirm with Qualcomm or a module vendor that a source-firmware module and licence are available.
2. **Baseline path:** the host combo chip with BlueZ and BlueALSA (or PipeWire) gives LDAC, aptX HD, AAC and SBC with no Qualcomm dependency. It works if the module plan slips.

**Future-proofing.** The Bluetooth SIG has reportedly adopted **High Data Throughput (HDT)**, which raises LE to 7.5 Mbps. A standard premium/lossless codec on top of it is expected in 2027. Keep the BT audio module on its own footprint or daughterboard so a hardware revision can adopt it.

### 6.3 USB-C

- USB 2.0 High-Speed is enough: 32-bit/384 kHz stereo is about 24.6 Mbit/s.
- Roles: device (UAC2 DAC mode, MTP), host (digital out), power sink (PD).
- Parts: a PD controller (e.g. TI TPS25750-class) and a 1S charger (e.g. TI BQ2589x-class).
- The second USB controller is internal, for the BT module.

---

## 7. Storage

| Storage | Spec | Use |
|---|---|---|
| eMMC 5.1 | 32 GB (or 128 GB if music lives internally; open question Q3) | Boot, OS A/B, data partition (DB, art cache, config) |
| microSD | UHS-I, SDXC (cards up to 2 TB), exFAT | Music library |
| RAM | 1–2 GB LPDDR4X | — |

---

## 8. Power

- **Battery:** 1S Li-ion/Li-po, about 4000 mAh (≈ 15 Wh). A phone-sized body has room for it.
- **PMIC:** NXP's companion PMIC for the 8ULP (check the recommended part, e.g. PCA9460).
- **Fuel gauge:** a low-quiescent ModelGauge-type gauge (e.g. MAX17055).
- **Charging:** USB-C PD, with an optional 80% limit.

**Power budget** *(allocation, not measured; check in spike S5)*

| Block | Wired playback, screen static | BT playback, screen static |
|---|---|---|
| SoC (A35 mostly asleep, DSP/SAI active, DDR self-refresh between bursts) | ≤ 300 mW | ≤ 300 mW |
| DAC + clocks | ≤ 80 mW | off |
| Amps (quiescent, IEM load) | ≤ 120 mW | off |
| BT audio module | off | ≤ 150 mW |
| E-ink (static image) | 0 mW | 0 mW |
| Misc (regulator losses, gauge, sensors) | ≤ 100 mW | ≤ 80 mW |
| **Total → battery life on 15 Wh** | **≤ 600 mW → ≥ 25 h** | **≤ 530 mW → ≥ 28 h** |

BT playback gets an ≥ 18 h target in the PRD because the radio's real draw varies a lot with codec and link quality.

---

## 9. Mechanical

- Envelope target: ≤ 165 × 85 × 16 mm, ≤ 250 g, set by the 6.13" panel (the Boox Palma 2 Pro uses the same panel class).
- Aluminium frame. Jacks on the top edge. Controls as in §5.
- **Antennas** at the top or bottom edge, away from the panel's metal backplane and the analog island.
- **Thermal:** under 1.5 W peak, passive cooling.

---

## 10. Prototyping kit (phase M0)

There are two display prototypes (A: colour Kaleido, B: small greyscale) that share one audio and compute kit. The decision process is in [PRD §8.1](PRD.md#81-display-evaluation-two-prototypes).

### 10.1 Step 1: feel (cheap, buy first)

| Item | For | Purpose |
|---|---|---|
| 3D-printed shell, ~160 × 82 × 14 mm, weighted to ~230 g | A | Pocket and hand test |
| 3D-printed shell, ~110 × 70 × 14 mm, weighted to ~160 g | B | Pocket and hand test |
| A shipping device with the 6.13" Kaleido 3 (e.g. Boox Palma 2 Pro) | A | Judge colour, speed and ghosting in real use. It runs Android, so it's for evaluation only, not development. |

Add the jack and button positions from §5 to the shells, so the controls can be judged too.

### 10.2 Step 2: function (development prototypes)

**Prototype A: colour**

| Item | Purpose | Notes |
|---|---|---|
| Kaleido 3 6"-class panel sample (ideally the 6.13" 1648×824) with on-cell touch and front light | The real panel | Ask E Ink distributors early: retail kits for this panel are rare, and panel lead times are long |
| Matching timing-controller board, or an RK3566 board with an EBC-compatible panel connector | Drive the panel from Linux | PineNote (RK3566 + 10.3" greyscale, mainline Linux) is the reference for the software stack if a Kaleido board slips |
| Waveform file for the panel lot | Correct greyscale, colour and ghosting | Comes from the panel vendor |

**Prototype B: greyscale**

| Item | Purpose | Notes |
|---|---|---|
| ~4" greyscale e-paper module with **fast partial refresh** (Waveshare / Good Display class; touch version if available) | The real panel | Check the partial-refresh time and number of grey levels on the datasheet; avoid "full refresh only" modules |
| Raspberry Pi 5 or an RK3566 board (SPI) | Drive the panel from Linux | SPI modules are slower than an EBC/EPDC-driven panel, so treat the speed as a lower bound |
| Capacitive touch overlay (I2C), if the module has no touch | Touch input | |

### 10.3 Shared kit (both prototypes)

| Item | Purpose |
|---|---|
| ES9039Q2M I2S DAC evaluation board | Bit-perfect Rust audio path (S2) |
| **FiiO BT11 or Air Link** (QCC5181) | aptX Lossless/Adaptive and LDAC over USB (S3) |
| A few physical buttons + a rotary encoder on GPIO | Button mapping and the hold switch |
| NXP **MCIMX8ULP-EVK** | EPDC, DSP audio offload, power measurement (S5) |
| Audio analyser (e.g. QuantAsylum QA403, or a rented Audio Precision) | THD+N, SNR, crosstalk |
| Power analyser (Joulescope / Otii) | Battery-life budget |

The DAC board, Bluetooth dongle and buttons move between the two prototype boards, so you only buy them once.

---

## 11. Candidate BOM summary

| Subsystem | Primary | Alternative |
|---|---|---|
| SoC | NXP i.MX 8ULP (EPDC variant) | Rockchip RK3566 |
| DAC | ESS ES9039Q2M | AKM AK4493SEQ · 2× Cirrus CS43131 (compact) |
| Headphone amp | 4× TI OPA1622 | — |
| Clocks | 45.1584 + 49.152 MHz low-phase-noise XOs | — |
| Analog regulators | LT3045 / LT3094 | TI TPS7A series |
| Display | Variant A: E Ink Kaleido 3 6.13" + on-cell touch + front light | Variant B: ~4" greyscale (Carta-class) + touch + front light |
| EPD PMIC | TI TPS65185 | Per SoC reference design |
| Wi-Fi/BT host | Infineon CYW5551x module | NXP IW612 module |
| BT audio | QCC5181-class module | Host stack only (LDAC) |
| Storage | 32 GB eMMC + microSD | 128 GB eMMC |
| Power | PD controller + 1S charger + ModelGauge fuel gauge + SoC PMIC | — |
| Battery | ≈ 4000 mAh 1S | — |

---

## 12. Certification and licensing

- Radio: FCC / CE (RED) / UKCA. Pre-certified modules reduce the scope.
- **Bluetooth SIG** qualification and listing.
- **Qualcomm aptX** licence (comes with the QCC module agreement). LDAC logo licensing (Sony) if the logo is used.
- Optional: Japan Audio Society **Hi-Res Audio / Hi-Res Audio Wireless** logos.
- Battery UN38.3; RoHS/REACH.

---

## Sources

- [NXP i.MX 8ULP product page](https://www.nxp.com/products/i.MX8ULP)
- [PineNote development](https://pine64.org/documentation/PineNote/Development/) · [rockchip-ebc DRM driver RFC (LKML, 2022)](https://lkml.iu.edu/hypermail/linux/kernel/2204.1/07934.html)
- [E Ink Kaleido 3](https://www.eink.com/brand/detail/Kaleido3) · [Boox Palma 2 Pro review](https://www.techradar.com/tablets/ereaders/onyx-boox-palma-2-pro-review) · [Gallery 3 refresh times (CNX Software)](https://cnx-software.com/2022/04/26/e-ink-gallery-3-color-epaper-offers-faster-refresh-rate-higher-resolution)
- [ESS ES9039Q2M (Mouser)](https://www.mouser.in/new/ess-technology/ess-technology-es9039q2m-converters/)
- [FiiO BT11](https://www.fiio.com/bt11) · [FiiO Air Link](https://fiio.com/airlink)
- [Infineon CYW5551x (Future Electronics)](https://www.futureelectronics.com/ftm/advanced-mobility/infineon-airoc-cyw55513-industrial-connected-microcontroller/) · [Infineon CYW55573](https://infineon.com/cms/en/product/wireless-connectivity/airoc-wi-fi-plus-bluetooth-combos/wi-fi-6-6e-802.11ax/cyw55573) · [NXP IW623 (CNX Software)](https://www.cnx-software.com/2025/08/25/nxp-iw623-soc-combines-2x2-tri-band-wi-fi-6e-with-bluetooth-le-audio/)
- [PipeWire Bluetooth codecs (Arch Wiki)](https://wiki.archlinux.org/title/Bluetooth_headset) · [BlueALSA](https://github.com/arkq/bluez-alsa)
- [LC3plus High Resolution over LE Audio, vendor-specific (Fraunhofer)](https://www.iis.fraunhofer.de/content/dam/iis/en/doc/ame/Whitepaper/lc3/LC3plus_HighResolution_VendorSpecific_BluetoothLEAudio.pdf)
- [Bluetooth 6.2](https://www.cnx-software.com/2025/11/05/bluetooth-6-2-gets-more-responsive-improves-security-usb-communication-and-testing-capabilities) · [HDT adoption (audioXpress)](https://audioxpress.com/news/bluetooth-sig-adopts-high-data-throughput-setting-the-stage-for-standardized-lossless-wireless-audio) · [HDT outlook (ABI Research)](https://www.abiresearch.com/market-research/insight/7788456-as-bluetooth-high-data-throughput-emerges-)
