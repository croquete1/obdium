// Compiled only in the two disposable chart benchmark copies.
// The UI event loops remain free to paint while the observer waits for a frame.
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, TryRecvError};
use std::task::Poll;

pub async fn wait(marker: String) -> io::Result<()> {
    let (send, receive) = mpsc::sync_channel(1);
    let mut launch = Some((send, marker));
    std::future::poll_fn(move |cx| {
        if let Some((send, marker)) = launch.take() {
            let wake = cx.waker().clone();
            std::thread::Builder::new().spawn(move || {
                let _ = send.send(exchange(&marker));
                wake.wake();
            })?;
        }
        match receive.try_recv() {
            Ok(result) => Poll::Ready(result),
            Err(TryRecvError::Empty) => Poll::Pending,
            Err(TryRecvError::Disconnected) => Poll::Ready(Err(io::Error::other("Observer lost"))),
        }
    })
    .await
}

fn exchange(marker: &str) -> io::Result<()> {
    println!("OBDIUM_FRAME {marker}");
    io::stdout().flush()?;
    let mut byte = [0];
    io::stdin().read_exact(&mut byte)?;
    if byte != [b'+'] {
        return Err(io::Error::other("Unexpected frame acknowledgement"));
    }
    Ok(())
}
