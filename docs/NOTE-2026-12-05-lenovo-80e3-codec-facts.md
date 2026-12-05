<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Lenovo 80E3: HDA codec facts

**Provenance.** Source: `https://bugs.launchpad.net/bugs/1456656/+attachment/4402707/+files/AlsaInfo.txt`,
fetched with `curl -L` on 2026-12-05. SHA-256:
`23b01a75cd591eb98904347d5707f56a140413ab38bb0fe25ac1d16bb4998cf2` (matches the
value pinned in the audio rung-0 design). The source file is not committed: it
contains details of another machine. Only the codec facts below are reproduced; no
host name, user name, kernel version, serial number, MAC address, or other hardware
appears here.

**Abbreviations.** `wcaps` is the widget-capabilities word as the ALSA report printed
it; `Pincap` is the pin-capabilities word; `Pin Default` is the pin default
configuration word. In a connection list, `*` marks the selected connection in the
dump.

## 1. Controllers

| PCI address | Vendor:Device | Class | Subsystem | Name in the report | Codec |
|---|---|---|---|---|---|
| 00:01.1 | `1002:9840` | `0403` | `17aa:3801` | AMD/ATI Kabini HDMI/DP Audio | ATI R6xx HDMI |
| 00:14.2 | `1022:780d` (rev 02) | `0403` | `17aa:3801` | AMD FCH Azalia Controller | Conexant CX20751/2 |

## 2. Codec identity

| Codec | Address | Vendor Id | Subsystem Id | Revision Id |
|---|---|---|---|---|
| Conexant CX20751/2 | 0 | `0x14f1510f` | `0x17aa3805` | `0x100100` |
| ATI R6xx HDMI | 0 | `0x1002aa01` | `0x00aa0100` | `0x100500` |

## 3. Conexant CX20751/2 - widget graph

Codec defaults: PCM rates `0x160` (44100, 48000, 96000), bits `0xe` (16, 20, 24),
formats `0x1` (PCM); default Amp-In caps `N/A`; default Amp-Out caps `N/A`.

### Node 0x10 - Audio Output
- wcaps `0xc1d`: Stereo Amp-Out R/L
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: ofs `0x4a`, nsteps `0x4a`, stepsize `0x03`, mute `1`
- Connection: none (converter)

### Node 0x11 - Audio Output
- wcaps `0xc1d`: Stereo Amp-Out R/L
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: ofs `0x4a`, nsteps `0x4a`, stepsize `0x03`, mute `1`
- Connection: none (converter)

### Node 0x12 - Beep Generator Widget
- wcaps `0x70000c`: Mono Amp-Out
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: ofs `0x07`, nsteps `0x07`, stepsize `0x0f`, mute `0`
- Connection: none

### Node 0x13 - Audio Input
- wcaps `0x100d1b`: Stereo Amp-In R/L
- Pincap: none
- Pin Default: none
- Amp-In caps: ofs `0x4a`, nsteps `0x50`, stepsize `0x03`, mute `1`
- Amp-Out caps: none
- Connection: 3 - `0x18 0x1a* 0x19`

### Node 0x14 - Audio Input
- wcaps `0x100d1b`: Stereo Amp-In R/L
- Pincap: none
- Pin Default: none
- Amp-In caps: ofs `0x4a`, nsteps `0x50`, stepsize `0x03`, mute `1`
- Amp-Out caps: none
- Connection: 3 - `0x19* 0x1a 0x15`

### Node 0x15 - Audio Mixer
- wcaps `0x20050b`: Stereo Amp-In
- Pincap: none
- Pin Default: none
- Amp-In caps: ofs `0x4a`, nsteps `0x4a`, stepsize `0x03`, mute `1`
- Amp-Out caps: none
- Connection: 2 - `0x10 0x11`

### Node 0x16 - Pin Complex
- wcaps `0x400581`: Stereo
- Pincap `0x0000001c`: OUT HP Detect
- Pin Default `0x04211040`: [Jack] HP Out at Ext Right
  - Conn = 1/8, Color = Black
  - DefAssociation = `0x4`, Sequence = `0x0`
- Amp-In caps: none
- Amp-Out caps: none
- Connection: 2 - `0x10* 0x11`

### Node 0x17 - Pin Complex
- wcaps `0x400501`: Stereo
- Pincap `0x00000010`: OUT
- Pin Default `0x90170110`: [Fixed] Speaker at Int N/A
  - Conn = Analog, Color = Unknown
  - DefAssociation = `0x1`, Sequence = `0x0`
  - Misc = NO_PRESENCE
- Amp-In caps: none
- Amp-Out caps: none
- Connection: 2 - `0x10 0x11*`

### Node 0x18 - Pin Complex
- wcaps `0x40048b`: Stereo Amp-In
- Pincap `0x00001124`: IN Detect
  - Vref caps: HIZ 80
- Pin Default `0x40f001f0`: [N/A] Other at Ext N/A
  - Conn = Unknown, Color = Unknown
  - DefAssociation = `0xf`, Sequence = `0x0`
  - Misc = NO_PRESENCE
- Amp-In caps: ofs `0x00`, nsteps `0x03`, stepsize `0x2f`, mute `0`
- Amp-Out caps: none
- Connection: none

### Node 0x19 - Pin Complex
- wcaps `0x40048b`: Stereo Amp-In
- Pincap `0x00001124`: IN Detect
  - Vref caps: HIZ 80
- Pin Default `0x04a11030`: [Jack] Mic at Ext Right
  - Conn = 1/8, Color = Black
  - DefAssociation = `0x3`, Sequence = `0x0`
- Amp-In caps: ofs `0x00`, nsteps `0x03`, stepsize `0x2f`, mute `0`
- Amp-Out caps: none
- Connection: none

### Node 0x1a - Pin Complex
- wcaps `0x40048b`: Stereo Amp-In
- Pincap `0x00000020`: IN
- Pin Default `0x95a70120`: [Fixed] Mic at Int Top
  - Conn = Analog, Color = Unknown
  - DefAssociation = `0x2`, Sequence = `0x0`
  - Misc = NO_PRESENCE
- Amp-In caps: ofs `0x00`, nsteps `0x03`, stepsize `0x2f`, mute `0`
- Amp-Out caps: none
- Connection: none

### Node 0x1b - Vendor Defined Widget
- wcaps `0xf00000`: Mono
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: none
- Connection: none

### Node 0x1c - Vendor Defined Widget
- wcaps `0xf00000`: Mono
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: none
- Connection: none

## 4. ATI R6xx HDMI - widget graph

Codec defaults: PCM rates `0x70` (32000, 44100, 48000), bits `0x2` (16), formats
`0x1` (PCM); default Amp-In caps `N/A`; default Amp-Out caps `N/A`.

### Node 0x02 - Audio Output
- wcaps `0x221`: Stereo Digital Stripe
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: none
- Connection: none (converter)

### Node 0x03 - Pin Complex
- wcaps `0x400381`: Stereo Digital
- Pincap `0x00000094`: OUT Detect HDMI
- Pin Default `0x185600f0`: [Jack] Digital Out at Int HDMI
  - Conn = Digital, Color = Unknown
  - DefAssociation = `0xf`, Sequence = `0x0`
- Amp-In caps: none
- Amp-Out caps: none
- Connection: 1 - `0x02`

### Node 0x04 - Audio Output
- wcaps `0x221`: Stereo Digital Stripe
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: none
- Connection: none (converter)

### Node 0x05 - Pin Complex
- wcaps `0x400381`: Stereo Digital
- Pincap `0x00000094`: OUT Detect HDMI
- Pin Default `0x585600f0`: [N/A] Digital Out at Int HDMI
  - Conn = Digital, Color = Unknown
  - DefAssociation = `0xf`, Sequence = `0x0`
- Amp-In caps: none
- Amp-Out caps: none
- Connection: 1 - `0x04`

### Node 0x06 - Audio Output
- wcaps `0x221`: Stereo Digital Stripe
- Pincap: none
- Pin Default: none
- Amp-In caps: none
- Amp-Out caps: none
- Connection: none (converter)

### Node 0x07 - Pin Complex
- wcaps `0x400381`: Stereo Digital
- Pincap `0x00000094`: OUT Detect HDMI
- Pin Default `0x585600f0`: [N/A] Digital Out at Int HDMI
  - Conn = Digital, Color = Unknown
  - DefAssociation = `0xf`, Sequence = `0x0`
- Amp-In caps: none
- Amp-Out caps: none
- Connection: 1 - `0x06`

## 5. The two answers

Speaker pin `0x17` connects to DAC node `0x11` (the selected connection in its list;
`0x10` is the alternative), and the headphone pin is `0x16` (it selects DAC `0x10`).
