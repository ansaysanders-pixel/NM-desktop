//! Wake-on-LAN and host power control over authenticated sessions.

use anyhow::{bail, ensure, Result};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

pub const ACTION_LOCK: u8 = 1;
pub const ACTION_SHUTDOWN: u8 = 2;
pub const ACTION_REBOOT: u8 = 3;
pub const ACTION_SLEEP: u8 = 4;
pub const ACTION_WOL: u8 = 5;

pub fn parse_mac(text: &str) -> Result<[u8; 6]> {
    let cleaned: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    ensure!(cleaned.len() == 12, "invalid MAC address");
    let mut mac = [0u8; 6];
    for i in 0..6 {
        mac[i] = u8::from_str_radix(&cleaned[i * 2..i * 2 + 2], 16)?;
    }
    Ok(mac)
}

pub fn magic_packet(mac: &[u8; 6]) -> [u8; 102] {
    let mut packet = [0u8; 102];
    packet[..6].fill(0xff);
    for i in 0..16 {
        packet[6 + i * 6..6 + (i + 1) * 6].copy_from_slice(mac);
    }
    packet
}

pub fn wake(mac: &[u8; 6]) -> Result<()> {
    let packet = magic_packet(mac);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    for addr in [SocketAddrV4::new(Ipv4Addr::BROADCAST, 9), SocketAddrV4::new(Ipv4Addr::BROADCAST, 7)] {
        let _ = socket.send_to(&packet, addr);
    }
    Ok(())
}

pub fn execute(action: u8, payload: &[u8]) -> Result<&'static str> {
    match action {
        ACTION_WOL => {
            ensure!(payload.len() == 6, "WoL requires a 6-byte MAC");
            let mut mac = [0u8; 6];
            mac.copy_from_slice(payload);
            wake(&mac)?;
            Ok("wake-on-lan broadcast sent")
        }
        ACTION_LOCK => {
            #[cfg(windows)]
            {
                #[link(name = "user32")]
                unsafe extern "system" { fn LockWorkStation() -> i32; }
                ensure!(unsafe { LockWorkStation() } != 0, "LockWorkStation failed");
                Ok("workstation locked")
            }
            #[cfg(not(windows))]
            bail!("lock is only supported on Windows")
        }
        ACTION_SHUTDOWN | ACTION_REBOOT | ACTION_SLEEP => {
            ensure!(std::env::var("NMDESK_POWER").as_deref() == Ok("1"), "power action disabled by host policy");
            #[cfg(windows)]
            {
                #[link(name = "kernel32")]
                unsafe extern "system" { fn ExitWindowsEx(flags: u32, reason: u32) -> i32; }
                #[link(name = "powrprof")]
                unsafe extern "system" { fn SetSuspendState(hibernate: i32, force: i32, wakeup: i32) -> i32; }
                let ok = unsafe {
                    match action {
                        ACTION_SHUTDOWN => ExitWindowsEx(0x0008 | 0x0800_0000, 0),
                        ACTION_REBOOT => ExitWindowsEx(0x0004 | 0x0800_0000, 0),
                        _ => SetSuspendState(0, 0, 0),
                    }
                };
                ensure!(ok != 0, "power action failed");
                match action {
                    ACTION_SHUTDOWN => Ok("shutdown initiated"),
                    ACTION_REBOOT => Ok("reboot initiated"),
                    _ => Ok("sleep initiated"),
                }
            }
            #[cfg(not(windows))]
            bail!("power control requires Windows")
        }
        _ => bail!("unsupported system action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_packet_layout() -> Result<()> {
        let mac = parse_mac("AA-BB-CC-DD-EE-FF")?;
        assert_eq!(mac, [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        let packet = magic_packet(&mac);
        assert_eq!(&packet[..6], &[0xff; 6]);
        assert_eq!(&packet[6..12], &mac);
        assert_eq!(&packet[96..102], &mac);
        assert!(parse_mac("not-a-mac").is_err());
        Ok(())
    }
}
