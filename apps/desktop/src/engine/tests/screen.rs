//! Showing a screen and watching one.

use aravan_core::screen::Plan;
use aravan_ui::link::{Exhibit, Film, Viewer};

use super::board::{Board, number_in};
use super::voice::{eventually, room, seat_of, sees};
use super::*;

const SIZE: (u32, u32) = (640, 360);

struct Hall {
    program: Program,
    link: Link,
    borya: Core,
    board: Board,
    _home: Home,
}

/// Both sit in a room, and there is a board to show.
async fn hall() -> Hall {
    hall_with(None).await
}

async fn hall_with(monitor: Option<u32>) -> Hall {
    let (home, board) = (Home::new(), Board::new(SIZE.0, SIZE.1));
    let gear = Gear {
        screens: Screens::over(Arc::new(board.clone())),
        monitor,
        ..Gear::default()
    };
    let (program, mut link, borya, _) = friends_with(&home, gear).await;
    let room = room(&mut link, &borya).await;
    order(&link, Command::Enter(room));
    borya.join_room(room).await.unwrap();
    sees(&mut link, |voice| {
        voice.own().is_some() && seat_of(voice, &borya).is_some()
    })
    .await;
    Hall {
        program,
        link,
        borya,
        board,
        _home: home,
    }
}

impl Hall {
    fn show(&self, which: Option<usize>) {
        let command = Command::ShowScreen {
            which,
            sharp: false,
            lines: 1440,
            fps: 120,
            sound: false,
        };
        order(&self.link, command);
    }

    async fn screens(&mut self) -> Vec<Exhibit> {
        order(&self.link, Command::Screens);
        hear(&mut self.link, |update| match update {
            Update::Screens(screens) => Some(screens),
            _ => None,
        })
        .await
    }

    /// Whether Borya sees that Anya shows her screen.
    async fn is_shown(&self) -> bool {
        let seated = self.borya.rooms().await.unwrap();
        let mut others = seated.iter().filter(|seat| seat.user != self.borya.user());
        others.any(|seat| seat.screen.is_some())
    }

    async fn viewers(&mut self) -> Vec<Viewer> {
        hear(&mut self.link, |update| match update {
            Update::Viewers(viewers) => Some(viewers),
            _ => None,
        })
        .await
    }

    /// Borya shows the board, and Anya watches it.
    async fn film(&mut self) -> Film {
        let board = self.borya.screens().await.unwrap().remove(0);
        let shown = self.borya.show_screen(&board, Plan::default(), false);
        shown.await.unwrap();
        let of = self.borya.node().device();
        sees(&mut self.link, |voice| {
            seat_of(voice, &self.borya).is_some_and(|seat| seat.shows.is_some())
        })
        .await;
        order(&self.link, Command::Watch(Some(of)));
        let film = film(&mut self.link).await;
        assert!(film.of == of);
        film
    }
}

/// Another monitor may be quicker, and the film goes on there.
#[tokio::test(flavor = "multi_thread")]
async fn friend_shows_no_more_than_the_monitor_can() {
    let mut hall = hall_with(Some(30)).await;
    let mut film = hall.film().await;
    film.pictures.changed().await.unwrap();
    let made = async |fps| {
        let viewers = hall.borya.viewers().await.unwrap();
        let mut pictures = viewers.iter().filter_map(|viewer| viewer.picture);
        pictures.any(|picture| picture.fps == fps)
    };
    eventually("a slow film", async || made(30).await).await;
    order(&hall.link, Command::Monitor(Some(144)));
    eventually("a quick film", async || made(60).await).await;
    hall.board.draw(5);
    eventually("the same film", async || number(&mut film) == Some(5)).await;
}

async fn film(link: &mut Link) -> Film {
    hear(link, |update| match update {
        Update::Film(film) => Some(film),
        _ => None,
    })
    .await
}

async fn failure(link: &mut Link) -> String {
    hear(link, |update| match update {
        Update::Failed { text, .. } => Some(text),
        _ => None,
    })
    .await
}

/// The number on the picture that waits for the window.
fn number(film: &mut Film) -> Option<u32> {
    let picture = film.pictures.borrow_and_update().clone()?;
    let size = picture.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    assert_eq!((width, height), SIZE);
    number_in(width, height, picture.as_bytes(0).unwrap().to_vec())
}

async fn is_over(film: &mut Film) {
    let over = async { while film.pictures.changed().await.is_ok() {} };
    timeout(PATIENCE, over).await.expect("the film goes on");
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_is_shown_and_stopped() {
    let mut hall = hall().await;
    let screens = hall.screens().await;
    assert!(screens.len() == 1 && screens[0].pixels == SIZE);
    hall.show(Some(0));
    eventually("the screen", async || hall.is_shown().await).await;
    let own = sees(&mut hall.link, |voice| {
        voice.own().is_some_and(|own| own.shows.is_some())
    });
    assert!(!own.await.own().unwrap().shows.unwrap().sound);
    order(&hall.link, Command::StopScreen);
    eventually("no screen", async || !hall.is_shown().await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_that_the_system_keeps_is_missed() {
    let mut hall = hall().await;
    hall.screens().await;
    let command = Command::ShowScreen {
        which: Some(0),
        sharp: true,
        lines: 720,
        fps: 60,
        sound: true,
    };
    order(&hall.link, command);
    let trouble = hear(&mut hall.link, |update| match update {
        Update::Trouble(text) => Some(text),
        _ => None,
    });
    assert!(trouble.await.contains("звук"));
    eventually("the screen", async || hall.is_shown().await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn viewers_are_told() {
    let mut hall = hall().await;
    hall.screens().await;
    hall.show(Some(0));
    eventually("the screen", async || hall.is_shown().await).await;
    let mut seats = hall.borya.rooms().await.unwrap().into_iter();
    let shown = seats.find(|seat| seat.screen.is_some()).unwrap().device;
    let mut watching = hall.borya.watch(shown, None).await.unwrap();
    let viewers = hall.viewers().await;
    assert!(viewers.len() == 1 && viewers[0].user == hall.borya.user());
    hall.board.draw(1);
    watching.picture().await.unwrap();
    // Nobody tells the program about this, it has to look.
    let picture = loop {
        if let Some(picture) = hall.viewers().await[0].picture {
            break picture;
        }
    };
    assert_eq!(picture.fps, 120, "as many as the person has chosen");
    drop(watching);
    while !hall.viewers().await.is_empty() {}
}

#[tokio::test(flavor = "multi_thread")]
async fn strange_number_shows_nothing() {
    let mut hall = hall().await;
    // There has been no list yet.
    hall.show(Some(0));
    failure(&mut hall.link).await;
    hall.screens().await;
    hall.show(Some(7));
    failure(&mut hall.link).await;
    assert!(!hall.is_shown().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_of_a_friend_comes_to_the_window() {
    let mut hall = hall().await;
    let mut film = hall.film().await;
    hall.board.draw(5);
    let seen = async {
        while number(&mut film) != Some(5) {
            film.pictures.changed().await.unwrap();
        }
    };
    timeout(PATIENCE, seen).await.expect("no picture");
}

/// The window may be busy or hidden while the pictures go on.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_last_picture_waits() {
    let mut hall = hall().await;
    let mut film = hall.film().await;
    timeout(PATIENCE, film.pictures.changed())
        .await
        .unwrap()
        .unwrap();
    for n in 1..=20 {
        hall.board.draw(n);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    eventually("the last one", async || number(&mut film) == Some(20)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn film_ends_with_the_show() {
    let mut hall = hall().await;
    let mut film = hall.film().await;
    hall.borya.stop_screen().await;
    is_over(&mut film).await;
    // Or the next show would look like the same one, which is no news.
    sees(&mut hall.link, |voice| {
        seat_of(voice, &hall.borya).is_some_and(|seat| seat.shows.is_none())
    })
    .await;
    // The person has closed it themselves.
    let mut film = hall.film().await;
    order(&hall.link, Command::Watch(None));
    is_over(&mut film).await;
    eventually("no viewers", async || {
        hall.borya.viewers().await.unwrap().is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_stops_watching() {
    let mut hall = hall().await;
    let _film = hall.film().await;
    let count = async |hall: &Hall| hall.borya.viewers().await.unwrap().len();
    eventually("a viewer", async || count(&hall).await == 1).await;
    hall.link = hall.program.engine.attach();
    eventually("nobody", async || count(&hall).await == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn watching_nobody_is_not_a_disaster() {
    let mut hall = hall().await;
    let nobody = hall.borya.node().device();
    order(&hall.link, Command::Watch(Some(nobody)));
    let mut film = film(&mut hall.link).await;
    failure(&mut hall.link).await;
    is_over(&mut film).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_still_see_the_screen_without_a_window() {
    let mut hall = hall().await;
    let mut air = hall.program.on_air.clone();
    assert!(
        *air.borrow_and_update()
            == Air {
                in_a_room: true,
                shows: false
            }
    );
    hall.screens().await;
    hall.show(Some(0));
    let is = async |air: &mut watch::Receiver<Air>, expected: Air| {
        let wait = air.wait_for(|air| *air == expected);
        assert!(timeout(PATIENCE, wait).await.is_ok(), "it is not told");
    };
    let shown = Air {
        in_a_room: true,
        shows: true,
    };
    is(&mut air, shown).await;

    // The window is closed.
    let (_, updates) = mpsc::unbounded_channel();
    let (commands, _) = mpsc::unbounded_channel();
    drop(std::mem::replace(
        &mut hall.link,
        Link { commands, updates },
    ));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(hall.is_shown().await && *air.borrow() == shown);

    // The room is gone while nobody looks.
    let room = hall.borya.rooms().await.unwrap()[0].channel;
    hall.borya.delete_channel(room).await.unwrap();
    is(&mut air, Air::default()).await;
}

/// The window asks about the screens and about the cameras at the same press,
/// and the two searches must not cut each other short. They used to share one
/// set of tasks, where whichever was asked for second killed the first, and
/// the list of screens never came.
#[tokio::test(flavor = "multi_thread")]
async fn asking_about_cameras_does_not_lose_the_screens() {
    let mut hall = hall().await;
    order(&hall.link, Command::Screens);
    order(&hall.link, Command::Cameras);
    let screens = hear(&mut hall.link, |update| match update {
        Update::Screens(screens) => Some(screens),
        _ => None,
    })
    .await;
    assert!(!screens.is_empty(), "the screens came anyway");
}
