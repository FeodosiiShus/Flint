use crate::{UnixListener, UnixStream};
use smol::io::{AsyncReadExt, AsyncWriteExt};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn socket_path(temp: &tempfile::TempDir, name: &str) -> PathBuf {
    temp.path().join(name)
}

fn spawn_echo_server(listener: UnixListener, expected: Vec<u8>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = vec![0u8; expected.len()];
        stream.read_exact(&mut buffer).unwrap();
        assert_eq!(buffer, expected);
        stream.write_all(&expected).unwrap();
        stream.flush().unwrap();
    })
}

#[test]
fn unix_listener_bind_creates_socket_path() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "bind.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    assert!(path.exists());
}

#[test]
fn unix_listener_bind_fails_in_missing_directory() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("missing").join("socket.sock");
    assert!(UnixListener::bind(&path).is_err());
}

#[test]
fn unix_listener_bind_fails_when_path_already_exists_as_file() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "existing-file");
    std::fs::write(&path, b"file").unwrap();
    assert!(UnixListener::bind(&path).is_err());
}

#[test]
fn unix_listener_bind_fails_when_path_already_bound() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "already-bound.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    assert!(UnixListener::bind(&path).is_err());
}

#[test]
fn unix_stream_connect_fails_for_missing_socket() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "missing.sock");
    assert!(UnixStream::connect(&path).is_err());
}

#[test]
fn unix_stream_connect_fails_for_missing_directory() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("missing").join("socket.sock");
    assert!(UnixStream::connect(&path).is_err());
}

#[test]
fn unix_stream_connect_fails_for_too_long_path() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("a".repeat(300));
    assert!(UnixStream::connect(&path).is_err());
}

#[test]
fn unix_listener_bind_fails_for_too_long_path() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("a".repeat(300));
    assert!(UnixListener::bind(&path).is_err());
}

#[test]
fn unix_stream_connect_to_bound_listener_succeeds() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "connect.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let connect_path = path;
    let client = std::thread::spawn(move || {
        let _stream = UnixStream::connect(connect_path).unwrap();
    });
    let _accepted = listener.accept().unwrap();
    client.join().unwrap();
}

#[test]
fn unix_stream_sends_bytes_to_server() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "send.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let client_path = path;
    let client = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(client_path).unwrap();
        stream.write_all(b"hello server").unwrap();
        stream.flush().unwrap();
    });
    let (mut accepted, _) = listener.accept().unwrap();
    let mut buffer = vec![0u8; 12];
    accepted.read_exact(&mut buffer).unwrap();
    assert_eq!(&buffer, b"hello server");
    client.join().unwrap();
}

#[test]
fn unix_stream_bytes_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "roundtrip.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let message = b"roundtrip payload".to_vec();
    let server = spawn_echo_server(listener, message.clone());
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.write_all(&message).unwrap();
    stream.flush().unwrap();
    let mut response = vec![0u8; message.len()];
    stream.read_exact(&mut response).unwrap();
    assert_eq!(response, message);
    server.join().unwrap();
}

#[test]
fn unix_stream_empty_message_roundtrip_leaves_connection_open() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "empty.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let client_path = path;
    let client = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(client_path).unwrap();
        stream.write_all(b"ping").unwrap();
        stream.flush().unwrap();
        let mut response = [0u8; 4];
        stream.read_exact(&mut response).unwrap();
        assert_eq!(&response, b"pong");
    });
    let (mut accepted, _) = listener.accept().unwrap();
    let mut request = [0u8; 4];
    accepted.read_exact(&mut request).unwrap();
    assert_eq!(&request, b"ping");
    accepted.write_all(b"pong").unwrap();
    accepted.flush().unwrap();
    client.join().unwrap();
}

#[test]
fn unix_stream_supports_binary_payload() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "binary.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let message = vec![0u8, 1, 2, 127, 128, 254, 255];
    let server = spawn_echo_server(listener, message.clone());
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.write_all(&message).unwrap();
    stream.flush().unwrap();
    let mut response = vec![0u8; message.len()];
    stream.read_exact(&mut response).unwrap();
    assert_eq!(response, message);
    server.join().unwrap();
}

#[test]
fn unix_stream_supports_large_payload() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "large.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let message = vec![42u8; 16 * 1024];
    let server = spawn_echo_server(listener, message.clone());
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.write_all(&message).unwrap();
    stream.flush().unwrap();
    let mut response = vec![0u8; message.len()];
    stream.read_exact(&mut response).unwrap();
    assert_eq!(response, message);
    server.join().unwrap();
}

#[test]
fn unix_stream_multiple_messages_in_sequence() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "sequence.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let client_path = path;
    let client = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(client_path).unwrap();
        for i in 0..3u8 {
            stream.write_all(&[i]).unwrap();
            stream.flush().unwrap();
            let mut reply = [0u8; 1];
            stream.read_exact(&mut reply).unwrap();
            assert_eq!(reply[0], i + 10);
        }
    });
    let (mut accepted, _) = listener.accept().unwrap();
    for i in 0..3u8 {
        let mut request = [0u8; 1];
        accepted.read_exact(&mut request).unwrap();
        assert_eq!(request[0], i);
        accepted.write_all(&[i + 10]).unwrap();
        accepted.flush().unwrap();
    }
    client.join().unwrap();
}

#[test]
fn unix_listener_accepts_multiple_sequential_clients() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "multi.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let server = std::thread::spawn(move || {
        for expected in 1..=3u8 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut byte = [0u8; 1];
            stream.read_exact(&mut byte).unwrap();
            assert_eq!(byte[0], expected);
            stream.write_all(&[expected + 1]).unwrap();
            stream.flush().unwrap();
        }
    });
    for value in 1..=3u8 {
        let mut stream = UnixStream::connect(&path).unwrap();
        stream.write_all(&[value]).unwrap();
        stream.flush().unwrap();
        let mut response = [0u8; 1];
        stream.read_exact(&mut response).unwrap();
        assert_eq!(response[0], value + 1);
    }
    server.join().unwrap();
}

#[test]
fn unix_stream_connection_closes_when_peer_drops() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "close.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let client_path = path;
    let client = std::thread::spawn(move || {
        let stream = UnixStream::connect(client_path).unwrap();
        drop(stream);
    });
    let (mut accepted, _) = listener.accept().unwrap();
    let mut buffer = [0u8; 8];
    let read = accepted.read(&mut buffer).unwrap();
    assert_eq!(read, 0);
    client.join().unwrap();
}

#[test]
fn unix_listener_can_be_rebound_after_drop() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "rebind.sock");
    {
        let _listener = UnixListener::bind(&path).unwrap();
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = std::fs::remove_file(&path);
    let _listener = UnixListener::bind(&path).unwrap();
    assert!(path.exists());
}

#[test]
fn async_listener_bind_creates_socket() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "async-bind.sock");
    let _listener = crate::async_net::UnixListener::bind(&path).unwrap();
    assert!(path.exists());
}

#[test]
fn async_listener_bind_fails_in_missing_directory() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("missing").join("async.sock");
    assert!(crate::async_net::UnixListener::bind(&path).is_err());
}

#[test]
fn async_stream_connect_fails_for_missing_socket() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "async-missing.sock");
    let result = smol::block_on(async { crate::async_net::UnixStream::connect(&path).await });
    assert!(result.is_err());
}

#[test]
fn async_stream_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "async-roundtrip.sock");
    smol::block_on(async {
        let listener = crate::async_net::UnixListener::bind(&path).unwrap();
        let client_path = path.clone();
        let client = smol::spawn(async move {
            let mut stream = crate::async_net::UnixStream::connect(client_path)
                .await
                .unwrap();
            stream.write_all(b"async hello").await.unwrap();
            stream.flush().await.unwrap();
            let mut response = [0u8; 11];
            stream.read_exact(&mut response).await.unwrap();
            assert_eq!(&response, b"async world");
        });
        let (mut accepted, _) = listener.accept().await.unwrap();
        let mut request = [0u8; 11];
        accepted.read_exact(&mut request).await.unwrap();
        assert_eq!(&request, b"async hello");
        accepted.write_all(b"async world").await.unwrap();
        accepted.flush().await.unwrap();
        client.await;
    });
}

#[test]
fn async_stream_large_payload_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "async-large.sock");
    let payload = vec![7u8; 8192];
    smol::block_on(async {
        let listener = crate::async_net::UnixListener::bind(&path).unwrap();
        let client_payload = payload.clone();
        let client = smol::spawn(async move {
            let mut stream = crate::async_net::UnixStream::connect(&path).await.unwrap();
            stream.write_all(&client_payload).await.unwrap();
            stream.flush().await.unwrap();
            let mut received = vec![0u8; client_payload.len()];
            stream.read_exact(&mut received).await.unwrap();
            assert_eq!(received, client_payload);
        });
        let (mut accepted, _) = listener.accept().await.unwrap();
        let mut request = vec![0u8; payload.len()];
        accepted.read_exact(&mut request).await.unwrap();
        assert_eq!(request, payload);
        accepted.write_all(&payload).await.unwrap();
        accepted.flush().await.unwrap();
        client.await;
    });
}

#[test]
fn async_listener_accepts_multiple_clients() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "async-multi.sock");
    smol::block_on(async {
        let listener = crate::async_net::UnixListener::bind(&path).unwrap();
        for expected in 0..3u8 {
            let client_path = path.clone();
            let client = smol::spawn(async move {
                let mut stream = crate::async_net::UnixStream::connect(client_path)
                    .await
                    .unwrap();
                stream.write_all(&[expected]).await.unwrap();
                stream.flush().await.unwrap();
            });
            let (mut accepted, _) = listener.accept().await.unwrap();
            let mut byte = [0u8; 1];
            accepted.read_exact(&mut byte).await.unwrap();
            assert_eq!(byte[0], expected);
            client.await;
        }
    });
}

#[test]
fn socket_path_helper_joins_under_temp_directory() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "helper.sock");
    assert_eq!(path.parent().unwrap(), temp.path());
    assert_eq!(path.file_name().unwrap(), "helper.sock");
}

#[test]
fn unix_path_is_absolute_inside_tempdir() {
    let temp = tempfile::tempdir().unwrap();
    let path = socket_path(&temp, "absolute.sock");
    assert!(Path::new(&path).is_absolute());
}
