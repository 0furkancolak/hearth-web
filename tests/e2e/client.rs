use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

/// Keeps a broken server from hanging the test run.
pub const PATIENCE: Duration = Duration::from_secs(10);

pub struct Response {
    pub status: u16,
    head: String,
    pub body: Vec<u8>,
}

impl Response {
    pub const LAST_CHUNK: &[u8] = b"0\r\n\r\n";

    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).unwrap()
    }

    pub fn parse(raw: &[u8]) -> Self {
        let end = raw.windows(4).position(|window| window == b"\r\n\r\n").expect("complete response head");
        let head = String::from_utf8(raw[..end].to_vec()).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        let mut response = Self { status, head, body: raw[end + 4..].to_vec() };
        if response.header("transfer-encoding") == Some("chunked") && !response.body.is_empty() {
            response.body = join_chunks(&response.body);
        }
        response
    }

    pub fn header(&self, wanted: &str) -> Option<&str> {
        let mut fields = self.head.lines().skip(1).filter_map(|line| line.split_once(": "));
        fields.find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value)
    }
}

fn join_chunks(mut raw: &[u8]) -> Vec<u8> {
    let mut joined = Vec::new();
    while raw != Response::LAST_CHUNK {
        let line_end = raw.windows(2).position(|window| window == b"\r\n").expect("complete chunk header");
        let size = std::str::from_utf8(&raw[..line_end]).unwrap();
        let (start, size) = (line_end + 2, usize::from_str_radix(size, 16).unwrap());
        joined.extend_from_slice(&raw[start..start + size]);
        raw = &raw[start + size + 2..];
    }
    joined
}

pub fn connect(address: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream.set_write_timeout(Some(PATIENCE)).unwrap();
    stream
}

/// Builds the request by hand so that odd paths reach the server unchanged.
pub fn request_text(method: &str, target: &str, headers: &[(&str, &str)]) -> String {
    let extra: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{extra}\r\n")
}

pub fn exchange(stream: &mut (impl Read + Write), request: &str) -> Response {
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    Response::parse(&raw)
}

pub fn send(address: SocketAddr, method: &str, target: &str, headers: &[(&str, &str)]) -> Response {
    exchange(&mut connect(address), &request_text(method, target, headers))
}

pub fn get(address: SocketAddr, target: &str) -> Response {
    send(address, "GET", target, &[])
}
