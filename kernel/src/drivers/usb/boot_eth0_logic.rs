// SPDX-License-Identifier: MPL-2.0
//! Pure status decisions for the boot-time eth0 product flow.
//!
//! Kept kernel-free so the kill-switch/status edge cases can be host-tested.

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum BootEth0Status {
    NotStarted,
    NoDevice,
    NoLink,
    NoLease,
    Lease,
}

impl BootEth0Status {
    pub const fn code(self) -> u8 {
        match self {
            Self::NotStarted => 0,
            Self::NoDevice => 1,
            Self::NoLink => 2,
            Self::NoLease => 3,
            Self::Lease => 4,
        }
    }

    pub const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::NoDevice,
            2 => Self::NoLink,
            3 => Self::NoLease,
            4 => Self::Lease,
            _ => Self::NotStarted,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PreDhcpDecision {
    NoDevice,
    NoLink,
    AttemptDhcp,
}

/// Decide whether the boot flow should attempt DHCP after USB enumeration and
/// bounded link settling.
///
/// An explicit link-down notification with zero RX evidence is reported as
/// `no link`; unknown/silent link state still attempts DHCP because CDC-ECM
/// hardware often omits link notifications while data works.
pub const fn pre_dhcp_decision(
    device_present: bool,
    explicit_link_down: bool,
    rx_frames_seen: bool,
) -> PreDhcpDecision {
    if !device_present {
        return PreDhcpDecision::NoDevice;
    }
    if explicit_link_down && !rx_frames_seen {
        return PreDhcpDecision::NoLink;
    }
    PreDhcpDecision::AttemptDhcp
}

pub const fn final_dhcp_status(bound: bool) -> BootEth0Status {
    if bound {
        BootEth0Status::Lease
    } else {
        BootEth0Status::NoLease
    }
}

// --- The evidence summary (OT-123, C1) ------------------------------------------
//
// The eth0 lines scroll off the boot console long before a photo can catch them
// (the Lenovo 80E3 has no serial port). `boot_eth0::evidence_summary()` prints
// this block again at the evidence point, just before the desktop takes the
// screen. It says how far the boot flow got and which USB devices were seen.
// It prints only the fields below, each in a fixed shape (decimal counts of at
// most ten digits, saturating as `9999999999+`, the
// 4-digit vid/pid, the 2-digit class, a route under 0x100000, and words from
// fixed lists or a driver's static name). So nothing that identifies the
// machine or the network fits in it: no MAC address in any common form, no
// IPv4 or IPv6 address, no serial-number string (`SeenDevice` has no field
// for one). The host test holds every line to those shapes.

use core::fmt;

/// What the boot flow reached and counted.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub status: BootEth0Status,
    /// DHCP discovers sent, out of `attempts_max`.
    pub attempts: u32,
    pub attempts_max: u32,
    /// Frames received from the adapter, and DHCP offers and acks among them.
    pub rx_frames: u64,
    pub offers: u64,
    pub acks: u64,
    /// Frames the adapter acknowledged sending.
    pub tx_complete: u64,
    /// DMA addresses the fence refused (must be 0).
    pub fence_refusals: u64,
    /// Error completions on the adapter's bulk data pipes (B-23: a halted
    /// pipe shows here even when its line has scrolled away). The
    /// notification pipe's completions are not counted.
    pub ep_errors: u64,
}

impl Evidence {
    pub const NOT_RUN: Evidence = Evidence {
        status: BootEth0Status::NotStarted,
        attempts: 0,
        attempts_max: 0,
        rx_frames: 0,
        offers: 0,
        acks: 0,
        tx_complete: 0,
        fence_refusals: 0,
        ep_errors: 0,
    };
}

/// Which host controller a USB device was enumerated on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UsbHost {
    Xhci,
    Ehci,
}

/// One enumerated USB device, as the summary prints it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SeenDevice {
    pub host: UsbHost,
    /// Root port, and the route string below it (0 on the root port itself;
    /// non-zero behind a hub).
    pub port: u8,
    pub route: u32,
    pub speed: &'static str,
    pub vid: u16,
    pub pid: u16,
    pub class: u8,
    /// The class driver that bound it, if any.
    pub claimed_by: Option<&'static str>,
}

/// At most this many devices are kept and printed; the rest are counted.
pub const SEEN_SHOWN: usize = 8;

/// The devices seen, as the summary needs them: the first [`SEEN_SHOWN`],
/// how many in all, and the adapter (the first device `cdc-ecm` claimed)
/// kept on its own, so the cap can't drop it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SeenLog {
    kept: [Option<SeenDevice>; SEEN_SHOWN],
    kept_len: usize,
    total: usize,
    adapter: Option<SeenDevice>,
}

impl SeenLog {
    pub const fn new() -> Self {
        Self {
            kept: [None; SEEN_SHOWN],
            kept_len: 0,
            total: 0,
            adapter: None,
        }
    }

    /// Record one enumerated device.
    pub fn note(&mut self, device: SeenDevice) {
        self.total = self.total.saturating_add(1);
        if self.kept_len < SEEN_SHOWN {
            self.kept[self.kept_len] = Some(device);
            self.kept_len += 1;
        }
        if self.adapter.is_none() && device.claimed_by == Some(CDC_ECM_DRIVER) {
            self.adapter = Some(device);
        }
    }

    pub fn kept(&self) -> impl Iterator<Item = &SeenDevice> {
        self.kept[..self.kept_len].iter().flatten()
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn adapter(&self) -> Option<&SeenDevice> {
        self.adapter.as_ref()
    }
}

impl Default for SeenLog {
    fn default() -> Self {
        Self::new()
    }
}

/// The driver name the adapter binds under.
pub const CDC_ECM_DRIVER: &str = "cdc-ecm";

pub const fn status_word(status: BootEth0Status) -> &'static str {
    match status {
        BootEth0Status::NotStarted => "not-run",
        BootEth0Status::NoDevice => "no-device",
        BootEth0Status::NoLink => "no-link",
        BootEth0Status::NoLease => "no-lease",
        BootEth0Status::Lease => "lease",
    }
}

/// The largest count printed as is: ten digits. A larger one prints as
/// `9999999999+`, so no field of the summary carries more than ten digits in
/// a row (a MAC written as twelve digits can't fit; relay 899).
pub const COUNT_MAX: u64 = 9_999_999_999;

/// A count, saturated at [`COUNT_MAX`] with a `+` marker.
pub struct Count(pub u64);

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 > COUNT_MAX {
            write!(f, "{COUNT_MAX}+")
        } else {
            write!(f, "{}", self.0)
        }
    }
}

/// The widest line the summary may print: 170 columns, the 1366-pixel
/// screen of the Lenovo runbook at 8 pixels a glyph (relay 1004 (2): one
/// line of all eight counters at their maxima was 201).
pub const LINE_MAX: usize = 1366 / 8;

/// `net-summary: eth0 status=… dhcp_attempts=…/… rx_frames=… offers=…
/// acks=…`: at most 128 characters.
pub struct StatusLine<'a>(pub &'a Evidence);

impl fmt::Display for StatusLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let e = self.0;
        write!(
            f,
            "net-summary: eth0 status={} dhcp_attempts={}/{} rx_frames={} offers={} acks={}",
            status_word(e.status),
            Count(u64::from(e.attempts)),
            Count(u64::from(e.attempts_max)),
            Count(e.rx_frames),
            Count(e.offers),
            Count(e.acks),
        )
    }
}

/// `net-summary: eth0 tx_complete=… fence_refusals=… ep_errors=…`: the
/// second status line, at most 90 characters.
pub struct IoLine<'a>(pub &'a Evidence);

impl fmt::Display for IoLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let e = self.0;
        write!(
            f,
            "net-summary: eth0 tx_complete={} fence_refusals={} ep_errors={}",
            Count(e.tx_complete),
            Count(e.fence_refusals),
            Count(e.ep_errors)
        )
    }
}

/// The route string's width: five 4-bit hub port numbers.
pub const ROUTE_MASK: u32 = 0xf_ffff;

/// One device: `net-summary: <label> host=… port=… route=… speed=… vid=…
/// pid=… class=… claimed=…`.
pub struct DeviceLine<'a> {
    pub label: &'a str,
    pub device: &'a SeenDevice,
}

impl fmt::Display for DeviceLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = self.device;
        write!(
            f,
            "net-summary: {} host={} port={} route={:#x} speed={} vid={:04x} pid={:04x} class={:02x} claimed={}",
            self.label,
            match d.host {
                UsbHost::Xhci => "xhci",
                UsbHost::Ehci => "ehci",
            },
            d.port,
            // The route string is 20 bits (xHCI 1.2 §8.9).
            d.route & ROUTE_MASK,
            d.speed,
            d.vid,
            d.pid,
            d.class,
            d.claimed_by.unwrap_or("none")
        )
    }
}

/// Emit the summary, one line per call of `emit`, in order:
/// - the two status lines;
/// - the adapter (the device `cdc-ecm` claimed), if there is one;
/// - when there is no adapter, every device kept (at most [`SEEN_SHOWN`]),
///   then one line counting the rest, or one line saying none was seen.
///   Hubs are handled by the host drivers and never offered to a class
///   driver, so they are not in the list.
///
/// The adapter comes from [`SeenLog::adapter`], not from the capped list,
/// so it is printed however many devices enumerated before it.
pub fn summary(evidence: &Evidence, seen: &SeenLog, mut emit: impl FnMut(&dyn fmt::Display)) {
    let total_seen = seen.total();
    emit(&StatusLine(evidence));
    emit(&IoLine(evidence));
    if let Some(adapter) = seen.adapter() {
        emit(&DeviceLine {
            label: "adapter",
            device: adapter,
        });
        return;
    }
    if total_seen == 0 {
        emit(&"net-summary: no usb devices enumerated (hubs are not listed)");
        return;
    }
    struct Nth(usize, usize);
    impl fmt::Display for Nth {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "usb {}/{}", Count(self.0 as u64), Count(self.1 as u64))
        }
    }
    let mut label = [0u8; 32];
    let mut shown = 0;
    for (i, d) in seen.kept().enumerate() {
        shown += 1;
        let n = fmt_into(&mut label, Nth(i + 1, total_seen));
        emit(&DeviceLine {
            label: n,
            device: d,
        });
    }
    if total_seen > shown {
        struct More(usize);
        impl fmt::Display for More {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    f,
                    "net-summary: ... {} more usb devices not shown",
                    Count(self.0 as u64)
                )
            }
        }
        emit(&More(total_seen - shown));
    }
}

/// Format `value` into `buf` and return it as text (truncated to `buf`).
fn fmt_into(buf: &mut [u8], value: impl fmt::Display) -> &str {
    struct W<'b> {
        buf: &'b mut [u8],
        len: usize,
    }
    impl fmt::Write for W<'_> {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let room = self.buf.len() - self.len;
            let n = s.len().min(room);
            self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            Ok(())
        }
    }
    let mut w = W {
        buf: &mut *buf,
        len: 0,
    };
    let _ = fmt::write(&mut w, format_args!("{value}"));
    let len = w.len;
    core::str::from_utf8(&buf[..len]).unwrap_or("usb ?")
}
