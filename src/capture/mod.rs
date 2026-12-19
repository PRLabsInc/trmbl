pub mod nstat;
pub mod packets;
pub mod quic;
pub mod system;

use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct Flow {
    pub key: (u8, u64),
    pub pid: i32,
    pub epid: i32,
    pub process: String,
    pub udp: bool,
    pub local: Option<SocketAddr>,
    pub remote: Option<SocketAddr>,
    pub loopback: bool,
    pub link: String,
    pub sent: u64,
    pub received: u64,
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub local_port: u16,
    pub remote: SocketAddr,
    pub udp: bool,
    pub host: Option<String>,
    pub wire: crate::kinds::Wire,
}

#[derive(Debug, Clone)]
pub struct PlainRequest {
    pub local_port: u16,
    pub remote: SocketAddr,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Listener {
    pub pid: i32,
    pub process: String,
    pub udp: bool,
    pub port: u16,
    pub only_here: bool,
}

pub enum Signal {
    Flow(Flow),
    Listening(Vec<Listener>),
    Ports(Vec<crate::ports::Reading>),
    Named(Named),
    Plain(PlainRequest),
    NamesOn,
    NamesOff(String),
}
