//! UDP transport isolated from Iroh's direct-path discovery for loss tests.
use iroh::endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit};
use iroh_base::CustomAddr;
use n0_watcher::{Direct, Watchable};
use std::{io, net::{Ipv4Addr, SocketAddr}, sync::Arc, task::{ready, Context, Poll}};
use tokio::{io::ReadBuf, net::UdpSocket};

pub fn address(host: bool) -> CustomAddr {
    CustomAddr::from_parts(0x20, &[u8::from(host)])
}

#[derive(Clone, Debug)]
pub struct ProxyTransport {
    socket: Arc<UdpSocket>,
    proxy: SocketAddr,
    local: CustomAddr,
    peer: CustomAddr,
    addresses: Watchable<Vec<CustomAddr>>,
}

impl ProxyTransport {
    pub async fn new(port: u16, host: bool) -> io::Result<Self> {
        let proxy = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        socket.connect(proxy).await?;
        let local = address(host);
        Ok(Self { socket: Arc::new(socket), proxy, addresses: Watchable::new(vec![local.clone()]), local, peer: address(!host) })
    }

    pub fn local_socket(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

impl CustomTransport for ProxyTransport {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(self.clone()))
    }
}

impl CustomEndpoint for ProxyTransport {
    fn watch_local_addrs(&self) -> Direct<Vec<CustomAddr>> {
        self.addresses.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.clone())
    }

    fn poll_recv(&mut self, cx: &mut Context<'_>, bufs: &mut [io::IoSliceMut<'_>],
                 metas: &mut [noq_udp::RecvMeta], infos: &mut [RecvInfo]) -> Poll<io::Result<usize>> {
        let Some(buffer) = bufs.first_mut() else { return Poll::Ready(Ok(0)); };
        let mut bytes = ReadBuf::new(buffer);
        ready!(self.socket.poll_recv(cx, &mut bytes))?;
        let length = bytes.filled().len();
        let meta = &mut metas[0];
        meta.addr = self.proxy;
        meta.len = length;
        meta.stride = length;
        meta.ecn = None;
        meta.dst_ip = None;
        infos[0] = RecvInfo::new(self.peer.clone(), Some(self.local.clone()));
        Poll::Ready(Ok(1))
    }
}

impl CustomSender for ProxyTransport {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr == &self.peer
    }

    fn poll_send(&self, cx: &mut Context<'_>, dst: &CustomAddr, _src: Option<&CustomAddr>,
                 transmit: &Transmit<'_>) -> Poll<io::Result<()>> {
        if !self.is_valid_send_addr(dst) || transmit.segment_size.is_some() {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid proxy datagram")));
        }
        let written = ready!(self.socket.poll_send(cx, transmit.contents))?;
        if written != transmit.contents.len() {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::WriteZero, "incomplete proxy datagram")));
        }
        Poll::Ready(Ok(()))
    }
}
