use core::time::Duration;
use std::io::{self, Read};

use esp_idf_svc::http::client::{Configuration, EspHttpConnection};
use esp_idf_svc::http::Method;
use esp_idf_svc::sys::esp_crt_bundle_attach;
use hal::http::HttpClient;
use hal::Fault;

use crate::or_fault::OrFault;

/// For the request line and one header. A release on GitHub is at an address of about a
/// thousand characters, and the default is 512 bytes.
const HEADER_BYTES: usize = 4 * 1024;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);

/// HTTP and HTTPS, trusting the certificate authorities that ESP-IDF includes.
pub struct EspHttpsClient;

struct Body<'a>(&'a mut EspHttpConnection);

impl Read for Body<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(io::Error::other)
    }
}

impl HttpClient for EspHttpsClient {
    fn fetch(&mut self, url: &str, read: &mut dyn FnMut(&mut dyn Read) -> Result<(), Fault>) -> Result<(), Fault> {
        let configuration = Configuration {
            timeout: Some(TIMEOUT),
            buffer_size: Some(HEADER_BYTES),
            buffer_size_tx: Some(HEADER_BYTES),
            crt_bundle_attach: Some(esp_crt_bundle_attach),
            ..Default::default()
        };
        fetch_with(&configuration, url, read)
    }
}

pub(crate) fn fetch_with(
    configuration: &Configuration,
    url: &str,
    read: &mut dyn FnMut(&mut dyn Read) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let mut connection = EspHttpConnection::new(configuration).or_fault("HTTP client")?;
    connection.initiate_request(Method::Get, url, &[]).or_fault("sending the request")?;
    connection.initiate_response().or_fault("waiting for the answer")?;
    let status = connection.status();
    if !(200..300).contains(&status) {
        return Err(Fault::new(format!("the server answered {status}")));
    }
    read(&mut Body(&mut connection))
}
