use std::num::NonZeroU32;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::serve::Listener;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

const HEADER_TIMEOUT: Duration = Duration::from_secs(100);

pub async fn serve(
    mut listener: TcpListener,
    router: Router,
    connection_limit: NonZeroU32,
    stopped: impl Future<Output = ()>,
) {
    let mut protocol = Builder::new(TokioExecutor::new()).http1_only();
    protocol.http1().timer(TokioTimer::new()).header_read_timeout(HEADER_TIMEOUT);

    let places = Arc::new(Semaphore::new(connection_limit.get() as usize));
    let connections = GracefulShutdown::new();
    let mut stopped = pin!(stopped);

    loop {
        let accepted = async {
            let place = places.clone().acquire_owned().await.expect("nothing closes the semaphore");
            let (stream, _) = Listener::accept(&mut listener).await;
            (place, stream)
        };
        let (place, stream) = tokio::select! {
            accepted = accepted => accepted,
            () = &mut stopped => break,
        };

        let service = TowerToHyperService::new(router.clone());
        let connection = protocol.serve_connection_with_upgrades(TokioIo::new(stream), service);
        let connection = connections.watch(connection.into_owned());

        tokio::spawn(async move {
            let _ = connection.await;
            drop(place);
        });
    }

    drop(listener);
    connections.shutdown().await;
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;

    use super::*;

    async fn open() -> (String, oneshot::Sender<()>, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (stop, stopped) = oneshot::channel();
        let slow = async || {
            tokio::time::sleep(Duration::from_secs(1)).await;
            "answered"
        };
        let router = Router::new().route("/", get(slow));
        let stopped = async {
            let _ = stopped.await;
        };
        (address, stop, tokio::spawn(serve(listener, router, NonZeroU32::MIN, stopped)))
    }

    async fn ask(address: &str) -> TcpStream {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(b"GET / HTTP/1.1\r\nhost: here\r\nconnection: close\r\n\r\n").await.unwrap();
        stream
    }

    async fn read(mut stream: TcpStream) -> String {
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }

    #[tokio::test(start_paused = true)]
    async fn an_unfinished_request_gives_its_place_to_the_next() {
        let (address, _stop, _serving) = open().await;
        let mut unfinished = TcpStream::connect(&address).await.unwrap();
        unfinished.write_all(b"GET / HTTP/1.1\r\nhost:").await.unwrap();

        assert!(read(ask(&address).await).await.ends_with("answered"));
        assert!(!read(unfinished).await.contains("200 OK"));
    }

    #[tokio::test]
    async fn stopping_waits_for_the_answer_under_way() {
        let (address, stop, serving) = open().await;
        let asked = ask(&address).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop.send(()).unwrap();

        assert!(read(asked).await.ends_with("answered"));
        serving.await.unwrap();
        assert!(TcpStream::connect(&address).await.is_err());
    }
}
