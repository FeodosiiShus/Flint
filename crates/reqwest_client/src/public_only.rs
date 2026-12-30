//! A client that only reaches web servers on public addresses, for fetching what an address
//! nobody has vouched for leads to.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::Arc,
};

use anyhow::{anyhow, bail};
use futures::future::{BoxFuture, FutureExt as _};
use http_client::{Host, HttpClient, RedirectPolicy, Url, http};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    redirect,
};

use super::ReqwestClient;

/// Whether `url` is an `http` or `https` address on its default port and without a login, whose host is not a name or
/// number of this computer or its network. What a name resolves to is checked on connecting.
pub fn is_public_web_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(address)) => is_public(IpAddr::V4(address)),
        Some(Host::Ipv6(address)) => is_public(IpAddr::V6(address)),
        Some(Host::Domain(domain)) => is_public_name(domain),
        None => false,
    }
}

fn is_public_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let is_local = ["localhost", "local", "internal", "home.arpa"]
        .iter()
        .any(|suffix| {
            name.strip_suffix(suffix)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        });
    // A name without a dot is one of the local network.
    name.contains('.') && !is_local
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    let is_reserved = first == 0
        || (first == 100 && (64..128).contains(&second))
        || (first == 192 && second == 0 && third == 0)
        || (first == 192 && second == 88 && third == 99)
        || (first == 198 && (18..20).contains(&second))
        || first >= 240;
    !(is_reserved
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_multicast()
        || address.is_documentation())
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    let [first, second, third, ..] = address.segments();
    // Only global unicast, without the ranges that lead elsewhere: Teredo, documentation, and
    // 6to4, which holds an IPv4 address.
    let is_special = (first == 0x2001 && (second < 0x0200 || second == 0x0db8))
        || (first == 0x3fff && second < 0x1000);
    if first == 0x2002 {
        let [a, b] = second.to_be_bytes();
        let [c, d] = third.to_be_bytes();
        return is_public_v4(Ipv4Addr::new(a, b, c, d));
    }
    (first & 0xe000) == 0x2000 && !is_special
}

/// Resolves names to their public addresses only, so that what is connected to is what was
/// checked.
struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<_> = found.filter(|address| is_public(address.ip())).collect();
            if public.is_empty() {
                return Err(format!("{} has no public address", name.as_str()).into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        }
        .boxed()
    }
}

/// Sends a request only to a public web server and follows no redirect: the caller asks for
/// the next address, which is checked like the first. It uses no proxy, which would resolve
/// names unchecked, keeps no cookies and sends no referrer.
pub struct PublicOnlyClient(ReqwestClient);

impl PublicOnlyClient {
    pub fn new(user_agent: &str) -> anyhow::Result<Self> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            http::header::USER_AGENT,
            reqwest::header::HeaderValue::from_str(user_agent)?,
        );
        let client = ReqwestClient::builder(None)
            .default_headers(headers)
            .dns_resolver(Arc::new(PublicResolver))
            .redirect_policy(redirect::Policy::none())
            .referer(false)
            .no_proxy()
            .build()?;
        Ok(Self(client.into()))
    }
}

impl HttpClient for PublicOnlyClient {
    fn user_agent(&self) -> Option<&http::HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        mut request: http::Request<http_client::AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<http_client::Response<http_client::AsyncBody>>> {
        request.extensions_mut().remove::<RedirectPolicy>();
        let checked = Url::parse(&request.uri().to_string())
            .map_err(|error| anyhow!(error))
            .and_then(|url| {
                if !is_public_web_url(&url) {
                    bail!("not a public web address");
                }
                Ok(())
            });
        match checked {
            Ok(()) => self.0.send(request),
            Err(error) => async move { Err(error) }.boxed(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_web_addresses_pass() {
        for (address, is_allowed) in [
            ("https://example.com/a", true),
            ("https://example.com:443/", true),
            ("https://example.com:8443/", false),
            ("http://example.com:443/", false),
            ("http://[3fff::1]/", false),
            ("http://192.88.99.1/", false),
            ("http://93.184.216.34/", true),
            ("http://[2606:2800:220:1::1]/", true),
            ("ftp://example.com/", false),
            ("https://user@example.com/", false),
            ("http://localhost/", false),
            ("http://a.localhost./", false),
            ("http://printer.local/", false),
            ("http://intranet/", false),
            ("http://127.1/", false),
            ("http://2130706433/", false),
            ("http://10.1.2.3/", false),
            ("http://172.16.0.1/", false),
            ("http://192.168.1.1/", false),
            ("http://169.254.169.254/", false),
            ("http://100.64.0.1/", false),
            ("http://0.0.0.0/", false),
            ("http://[::1]/", false),
            ("http://[fe80::1]/", false),
            ("http://[fd00::1]/", false),
            ("http://[::ffff:127.0.0.1]/", false),
            ("http://[2002:7f00:1::]/", false),
            ("http://[64:ff9b::7f00:1]/", false),
        ] {
            let url = Url::parse(address).expect("the address parses");
            assert_eq!(is_public_web_url(&url), is_allowed, "{address}");
        }
    }

    /// A public name can point at this computer, so the check is on the address connected to.
    #[test]
    fn a_name_that_resolves_to_this_computer_is_not_connected_to() {
        let name: Name = "localhost".parse().expect("a name");
        let resolved = crate::runtime().block_on(PublicResolver.resolve(name));
        assert!(resolved.is_err());
    }
}
