//! Wi-Fi connections for the read-only Music service.
use idevice::{Idevice, IdeviceError, pairing_file::PairingFile, provider::IdeviceProvider};
use std::{
    fmt,
    future::Future,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    pin::Pin,
    time::Duration,
};

pub struct WifiProvider {
    address: IpAddr,
    pairing: PairingFile,
    label: String,
}

impl fmt::Debug for WifiProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WifiProvider").field("address", &self.address).finish_non_exhaustive()
    }
}

impl WifiProvider {
    pub fn new(address: IpAddr, pairing: PairingFile, label: &str) -> Self {
        Self { address, pairing, label: label.to_owned() }
    }
}

fn wake(address: IpAddr, mac: &str) {
    let octets = mac.split(':').map(|part| u8::from_str_radix(part, 16))
        .collect::<Result<Vec<_>, _>>();
    let Ok(octets) = octets else { return };
    if octets.len() != 6 { return; }
    let mut packet = vec![0xff; 6];
    for _ in 0..16 { packet.extend_from_slice(&octets); }
    let local = match address {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    if let Ok(socket) = UdpSocket::bind(SocketAddr::new(local, 0)) {
        let _ = socket.send_to(&packet, SocketAddr::new(address, 9));
    }
}

impl IdeviceProvider for WifiProvider {
    fn connect(&self, port: u16) -> Pin<Box<dyn Future<Output = Result<Idevice, IdeviceError>> + Send>> {
        let address = self.address;
        let mac = self.pairing.wifi_mac_address.clone();
        let label = self.label.clone();
        Box::pin(async move {
            let connecting = tokio::net::TcpStream::connect(SocketAddr::new(address, port));
            tokio::pin!(connecting);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
            let stream = loop {
                wake(address, &mac);
                let next = deadline.min(tokio::time::Instant::now() + Duration::from_secs(1));
                if let Ok(result) = tokio::time::timeout_at(next, &mut connecting).await {
                    break result?;
                }
                if tokio::time::Instant::now() >= deadline {
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "Wi-Fi 連線逾時").into());
                }
            };
            stream.set_nodelay(true)?;
            Ok(Idevice::new(Box::new(stream), label))
        })
    }

    fn label(&self) -> &str { &self.label }

    fn get_pairing_file(&self) -> Pin<Box<dyn Future<Output = Result<PairingFile, IdeviceError>> + Send>> {
        let pairing = self.pairing.clone();
        Box::pin(async move { Ok(pairing) })
    }
}
