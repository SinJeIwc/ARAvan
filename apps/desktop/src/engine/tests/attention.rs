//! Which of two computers calls the person.

use super::voice::eventually;
use super::*;

/// Anya has the program here and one more computer. Borya writes to her.
struct Two {
    program: Program,
    link: Link,
    hand: Arc<Hand>,
    other: Core,
    borya: Core,
    channel: ChannelId,
    _homes: [Home; 3],
}

impl Two {
    async fn new(hand: Hand) -> Two {
        let homes = [Home::new(), Home::new(), Home::new()];
        let [at_borya, laptop, here] = &homes;
        let borya = Core::create(at_borya.config(&[]), "Наши", "Боря").await;
        let borya = borya.unwrap();
        let invite = borya.invite().await.unwrap();
        let other = Core::join(laptop.config(&[&borya]), &invite, "Аня").await;
        let other = other.unwrap();
        let hand = Arc::new(hand);
        let program = start_with(here.config(&[&borya, &other]), here, hand.clone());
        let mut link = program.engine.attach();
        let recover = Command::Recover {
            phrase: other.phrase().unwrap().unwrap(),
            link: borya.device_link().await.unwrap(),
            others: aravan_ui::link::Others::Kept,
        };
        order(&link, recover);
        let group = group(&mut link).await;
        let channel = group.channels[0].id;
        let both = async || other.peers().await.unwrap().len() == 2;
        eventually("both computers", both).await;
        Two {
            program,
            link,
            hand,
            other,
            borya,
            channel,
            _homes: homes,
        }
    }

    /// Whether this computer calls her when Borya writes something new.
    async fn calls(&mut self, text: &str) -> bool {
        self.hear_borya(text).await;
        self.program.notices.try_recv().is_ok()
    }

    /// Until the program has done everything it does about the message.
    async fn hear_borya(&mut self, text: &str) {
        let channel = self.channel;
        self.borya.send(channel, text, None).await.unwrap();
        while message(&mut self.link).await.text.as_deref() != Some(text) {}
        order(&self.link, Command::Load { channel, count: 0 });
        page(&mut self.link).await;
    }

    async fn unread(at: &Core) -> usize {
        let unread = at.unread().await.unwrap().into_values();
        unread.map(|unread| unread.messages).sum()
    }

    /// The news from the other computer takes a while.
    async fn comes_to_call(&mut self, expected: bool, text: &str) {
        let what = format!("calls: {expected}");
        eventually(&what, async || self.calls(text).await == expected).await;
    }
}

const REST: Option<u64> = Some(10);
const WORK: Option<u64> = Some(0);

#[tokio::test(flavor = "multi_thread")]
async fn notice_goes_where_the_person_is() {
    let mut two = Two::new(Hand::default()).await;
    // Nobody is anywhere, so both of them call.
    two.hand.rest(REST);
    assert!(two.calls("есть кто?").await);
    two.other.set_used(true);
    two.comes_to_call(false, "ты за ноутом").await;
    // Someone may have just moved from one to the other.
    two.hand.rest(Some(2));
    assert!(two.calls("ты здесь").await);
    two.hand.rest(REST);
    assert!(!two.calls("а теперь там").await);
    two.other.set_used(false);
    two.comes_to_call(true, "и там никого").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn call_by_name_follows_the_same_rule() {
    let mut two = Two::new(Hand::default()).await;
    two.hand.rest(REST);
    two.other.set_used(true);
    two.comes_to_call(false, "@Аня, ты где?").await;
    two.hand.rest(WORK);
    assert!(two.calls("@Аня, вот ты где!").await);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_computer_hears_where_the_person_is() {
    let hand = Hand::default();
    hand.rest(WORK);
    let two = Two::new(hand).await;
    let other = &two.other;
    eventually("she is here", async || other.is_used_elsewhere()).await;
    two.hand.rest(REST);
    eventually("she is gone", async || !other.is_used_elsewhere()).await;
}

/// The window at home is open at the talk, and the person is somewhere else.
#[tokio::test(flavor = "multi_thread")]
async fn forgotten_window_reads_nothing() {
    let mut two = Two::new(Hand::default()).await;
    two.hand.rest(WORK);
    order(&two.link, Command::Look(Some(two.channel)));
    two.hear_borya("прочитано дома").await;
    let has_come = async || {
        let found = two.other.search("дома", None, None, 1).await;
        !found.unwrap().is_empty() && Two::unread(&two.other).await == 0
    };
    eventually("read", has_come).await;
    two.hand.rest(REST);
    assert!(two.calls("дома никого").await);
    eventually("news", async || Two::unread(&two.other).await == 1).await;
    // Longer than the news about what is read takes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(Two::unread(&two.other).await, 1);
    two.hand.rest(WORK);
    eventually("read", async || Two::unread(&two.other).await == 0).await;
}

/// Then the window has to do.
#[tokio::test(flavor = "multi_thread")]
async fn system_may_not_tell_about_the_hands() {
    let mut two = Two::new(Hand::default()).await;
    two.other.set_used(true);
    two.comes_to_call(false, "ты за ноутом").await;
    two.program.engine.set_in_front(true);
    two.comes_to_call(true, "окно впереди").await;
    let other = &two.other;
    eventually("she is here", async || other.is_used_elsewhere()).await;
    two.program.engine.set_in_front(false);
    two.comes_to_call(false, "и снова нет").await;
}
