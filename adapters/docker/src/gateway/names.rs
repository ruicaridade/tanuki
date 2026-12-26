use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

const PORT: u16 = 53;
const LARGEST_MESSAGE: usize = 4096;
const MOST_QUESTIONS: usize = 256;
const ANSWER_LIMIT: Duration = Duration::from_secs(5);

pub async fn answer(resolver: Ipv4Addr) -> io::Result<()> {
    let resolver = SocketAddr::from((resolver, PORT));
    let room = Arc::new(Semaphore::new(MOST_QUESTIONS));
    let datagrams = Arc::new(UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).await?);
    let streams = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).await?;
    let mut question = vec![0; LARGEST_MESSAGE];

    loop {
        tokio::select! {
            received = datagrams.recv_from(&mut question) => {
                let Ok((size, asker)) = received else { continue };
                let Ok(place) = room.clone().try_acquire_owned() else { continue };
                let question = question[..size].to_vec();
                tokio::spawn(answer_datagram(datagrams.clone(), resolver, question, asker, place));
            }
            accepted = streams.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let Ok(place) = room.clone().try_acquire_owned() else { continue };
                tokio::spawn(answer_stream(stream, resolver, place));
            }
        }
    }
}

async fn answer_datagram(
    datagrams: Arc<UdpSocket>,
    resolver: SocketAddr,
    question: Vec<u8>,
    asker: SocketAddr,
    place: OwnedSemaphorePermit,
) {
    let asking = async {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        socket.connect(resolver).await?;
        socket.send(&question).await?;

        let mut answer = vec![0; LARGEST_MESSAGE];
        let size = socket.recv(&mut answer).await?;
        datagrams.send_to(&answer[..size], asker).await
    };

    timeout(ANSWER_LIMIT, asking).await.ok();
    drop(place);
}

async fn answer_stream(mut stream: TcpStream, resolver: SocketAddr, place: OwnedSemaphorePermit) {
    let asking = async {
        let mut asked = TcpStream::connect(resolver).await?;
        copy_bidirectional(&mut stream, &mut asked).await
    };

    timeout(ANSWER_LIMIT, asking).await.ok();
    drop(place);
}
