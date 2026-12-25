//! Shows how other devices on the network reach the server.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
};

use qrcode::{QrCode, render::unicode::Dense1x2};

use crate::log;

/// Reserved for documentation (RFC 5737), so it is never a real host.
const SOME_REMOTE_ADDRESS: (Ipv4Addr, u16) = (Ipv4Addr::new(192, 0, 2, 1), 9);

pub fn show_network_address(scheme: &str, port: u16) {
    let Ok(address) = network_address() else {
        return log::warning(format_args!("this computer does not seem to be on a network"));
    };
    let url = format!("{scheme}://{}/", SocketAddr::new(address, port));
    log::info(format_args!("everyone on this network can open {url}"));
    if let Some(code) = qr_code(&url) {
        log::info(format_args!("{code}"));
    }
}

/// The address this computer uses towards others. Connecting a UDP socket only chooses
/// a route; nothing is sent.
fn network_address() -> io::Result<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(SOME_REMOTE_ADDRESS)?;
    Ok(socket.local_addr()?.ip())
}

fn qr_code(url: &str) -> Option<String> {
    let code = QrCode::new(url).ok()?;
    let mut image = code.render::<Dense1x2>();
    // Swapped, because the text of most terminals is light on a dark background.
    Some(image.dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).build())
}
