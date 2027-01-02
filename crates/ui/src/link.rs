//! What the window and the rest of the program tell each other.
//!
//! Nothing here can be printed with `{:?}`: these types carry messages, invites
//! and the recovery phrase, and those must not end up in a log.

use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    BlobHash, ChannelId, ChannelLook, Cover, DeviceId, EventId, Hlc, Look, OrderKey, Right, Rights,
    Role, RoleCard, RoleId, StoryCard, Taken, UserId,
};
use gpui_kit::{RenderImage, SharedString};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;

use crate::look::{Set, Taste};
use crate::words::group::UNKNOWN;

/// The window's end. When the window is gone, the program goes on without it.
pub struct Link {
    pub commands: UnboundedSender<Command>,
    pub updates: UnboundedReceiver<Update>,
}

pub enum Command {
    Create {
        group: String,
        name: String,
    },
    Join {
        link: String,
        name: String,
    },
    Recover {
        phrase: String,
        link: String,
        others: Others,
    },
    /// The person sees the end of this channel right now.
    Look(Option<ChannelId>),
    /// The last messages of a channel.
    Load {
        channel: ChannelId,
        count: usize,
    },
    /// The page before this message.
    Older {
        channel: ChannelId,
        before: OrderKey,
    },
    /// The page after this message.
    Newer {
        channel: ChannelId,
        after: OrderKey,
    },
    /// This message among its neighbours.
    Around {
        channel: ChannelId,
        message: EventId,
    },
    /// `draft` comes back in [`Update::Sent`] or [`Update::Failed`].
    Send {
        draft: u64,
        channel: ChannelId,
        text: String,
        reply_to: Option<EventId>,
        files: Vec<Enclosure>,
    },
    Edit {
        draft: u64,
        id: EventId,
        text: String,
    },
    Delete(EventId),
    React {
        message: EventId,
        emoji: String,
        put: bool,
    },
    /// Get this file from friends, however large or strange it is.
    Fetch(BlobHash),
    /// Loads it and puts a copy into the downloads. Answered with
    /// [`Update::Saved`], unless the file turns out to be dangerous and the
    /// person has not been told so.
    Take(File),
    /// The person does not wait for this file any more. What has come of it
    /// goes away.
    Stop(BlobHash),
    /// Is this what it is called? Answered with [`Update::Disguised`] if not.
    LookInside(PathBuf),
    /// Answered with [`Update::Seen`] as soon as the picture is here.
    See(BlobHash),
    /// Makes a copy with a name, in the downloads if there is no folder.
    Save {
        file: BlobHash,
        name: String,
        folder: Option<PathBuf>,
        then: Then,
    },
    /// Opens a page that tells what antiviruses think of this file.
    Check(BlobHash),
    /// Nobody in the group will keep this file.
    Block(BlobHash),
    /// Messages with all these words, answered with [`Update::Found`]. `None`
    /// is every channel, and `before` is the last one that is known already.
    Search {
        words: String,
        channel: Option<ChannelId>,
        before: Option<OrderKey>,
    },
    /// The person is writing something here right now.
    Typing(ChannelId),
    /// Only calls are told about in a muted channel.
    Mute {
        channel: ChannelId,
        muted: bool,
    },
    /// To write in, or a room to talk in.
    AddChannel {
        name: String,
        for_voice: bool,
        look: ChannelLook,
    },
    /// A room as well.
    ChangeChannel {
        channel: ChannelId,
        name: String,
        look: ChannelLook,
    },
    /// With everything that was said there.
    DeleteChannel(ChannelId),
    /// The album of the group. There can be only one.
    MakeStories,
    /// Answered with [`Update::ShowStory`].
    AddStory(StoryCard),
    ChangeStory {
        story: EventId,
        card: StoryCard,
    },
    /// Its photos stay in the album.
    DeleteStory(EventId),
    /// `None` gives the usual cover back.
    SetCover {
        story: EventId,
        cover: Option<NewCover>,
    },
    /// Look at what is going to the album, also at everything in the folders.
    /// Answered with [`Update::Shots`], a few at a time.
    Examine(Vec<PathBuf>),
    /// The same with a picture that has come to the chat.
    ExamineFile {
        file: BlobHash,
        name: String,
    },
    /// The person has changed their mind.
    ForgetShots,
    /// Put them into the album. Goes on without the window as well, see
    /// [`Update::Adding`].
    AddShots {
        /// Events to make first.
        stories: Vec<StoryCard>,
        shots: Vec<Chosen>,
        /// Take the place where they were taken out of them.
        wash: bool,
    },
    /// All of them or none.
    ChangePhotos(Vec<PhotoChange>),
    DeletePhotos(Vec<EventId>),
    /// Get this file and never let it go.
    Keep(BlobHash),
    /// Answered with [`Update::Keepers`].
    AskKeepers(BlobHash),
    /// Copies of all its photos go into a new folder in this one. `None` is
    /// for those without an event. Answered with [`Update::StorySaved`].
    SaveStory {
        story: Option<EventId>,
        folder: PathBuf,
    },
    /// Move our photos out of the album that nobody sees.
    GatherStrays,
    /// All originals of the album are here, or only the small copies. Answered
    /// with [`Update::Space`].
    KeepOriginals(bool),
    /// Whether photos in the chat lose the place where they were taken.
    /// Answered with [`Update::Space`].
    Wash(bool),
    /// How the friends call us from now on.
    SetName(String),
    RenameGroup(String),
    /// Sit down in this voice room, and leave the one before it.
    Enter(ChannelId),
    Leave,
    /// Who hears whom, in the room and in the next one. Whoever is deaf is not
    /// heard either.
    Hush {
        muted: bool,
        deaf: bool,
    },
    /// How voices are taken and played. Answered with [`Update::Sound`].
    Sound(SoundChange),
    /// The microphone listens for a few seconds, and then the person hears
    /// themselves the way friends would. Answered with [`Update::Trial`]. In a
    /// room nothing happens: the microphone is busy.
    BeginTrial,
    /// They have said enough.
    ListenToTrial,
    EndTrial,
    /// Opens the microphone and begins a voice note. Answered with
    /// [`Update::Note`], which says whether it really began.
    Record,
    /// Ends the note and sends what was said into the channel. The sound
    /// itself never comes to the window: the program keeps it and puts it
    /// into the message on its own.
    SendNote {
        draft: u64,
        channel: ChannelId,
        reply_to: Option<EventId>,
    },
    /// Closes the microphone but keeps what was said, for the person to send
    /// or throw away themselves. The note is as long as it may be, so taking
    /// sound further would add nothing and holding the microphone would take
    /// it from everything else. Answered with [`Update::NoteHeld`], or with
    /// [`Update::Note(false)`] when nothing was said into it.
    HoldNote,
    /// Ends the note and throws it away.
    DropNote,
    /// Asks what is said in a voice note that has come. It takes minutes, and
    /// the answers are [`Update::Heard`].
    Hear(BlobHash),
    /// The person does not want to wait for it after all.
    StopHearing(BlobHash),
    /// Answered with [`Update::Devices`].
    AskDevices,
    /// Answered with [`Update::Paths`].
    AskPaths,
    /// Answered with [`Update::Network`] in a few seconds.
    CheckNetwork,
    /// Answered with [`Update::Firewall`].
    AskFirewall,
    /// The system asks the person whether it may be done, and that may take
    /// them a while. Answered with [`Update::Firewall`].
    PassFirewall,
    /// Answered with [`Update::Space`].
    AskSpace,
    /// So many bytes are for files from now on. Answered with
    /// [`Update::Space`].
    GiveSpace(u64),
    /// Answered with [`Update::Space`].
    LoadByItself(Automatic),
    /// Puts what the program has been doing into the downloads and shows it
    /// there.
    SaveDiary,
    /// The next key that is pressed becomes the key to talk; `false` keeps the
    /// one before.
    ChooseKey(bool),
    /// What can be shown? Answered with [`Update::Screens`].
    Screens,
    /// Friends in the room can watch it from now on.
    ShowScreen {
        /// The number in the last list, or nothing to let the system ask.
        which: Option<usize>,
        /// For text rather than for games.
        sharp: bool,
        /// No picture is higher than this.
        lines: u32,
        /// So many in a second, if everything can keep up.
        fps: u32,
        /// Together with what the computer plays.
        sound: bool,
    },
    StopScreen,
    /// Answered with [`Update::Film`]. Only one screen is watched at a time.
    Watch(Option<DeviceId>),
    /// How loud the computer is whose screen we watch.
    WatchVolume(f32),
    /// So many pictures in a second the monitor shows that the window is on.
    /// `None` if the system does not tell.
    Monitor(Option<u32>),
    /// The button to talk in the window is held.
    Talk(bool),
    /// 1 is as loud as they speak.
    Volume {
        friend: UserId,
        volume: f32,
    },
    /// A picture made by [`crate::look::face::avatar`], or nothing.
    Avatar(Option<Vec<u8>>),
    /// What friends see besides the picture.
    Wear(Look),
    GiveRole {
        user: UserId,
        role: Role,
    },
    /// All of them or none.
    ChangeRoles(Vec<RoleChange>),
    Suspend {
        user: UserId,
        suspended: bool,
    },
    Remove(UserId),
    /// Answered with [`Update::Invites`].
    AskInvites,
    CancelInvite(EventId),
    /// What this person has decided about the others. Answered with
    /// [`Update::Decisions`].
    AskDecisions(UserId),
    /// It was not them. Everything from this decision on is undone.
    Disown {
        by: UserId,
        decision: EventId,
    },
    /// Something that a thief at this computer must not be able to do.
    /// Answered with [`Update::Sworn`].
    Swear {
        deed: Deed,
        /// The 24 words of the person.
        words: String,
    },
    /// To the first screen. Nothing that is here gets lost.
    StartOver,
    /// Back to the group that is still here.
    GoBack,
    /// Answered with [`Update::Secret`].
    Ask(Question),
    /// The person has seen the 24 words. If they are written down, they have to
    /// be erased from this computer.
    WordsSeen {
        written: bool,
    },
    Autostart(bool),
    /// The window wears it already, it only has to be remembered.
    Taste(Taste),
    /// Keep it to be behind the window. Made by
    /// [`crate::scene::Picture::prepare`], and answered with
    /// [`Update::Picture`].
    Picture(Vec<u8>),
    /// Keep these looks of the person's own instead of those that were there.
    Sets(Vec<Set>),
    /// Get the new version. It is put on with the next start of the program.
    FetchNews,
    /// Put the new version on right now.
    Restart,
    /// The page where a person can take the new version by hand.
    ReleasePage,
}

/// A version that is newer than this one.
#[derive(Clone, PartialEq, Eq)]
pub struct News {
    pub version: String,
    /// What is new, for people.
    pub about: String,
    pub step: Step,
}

/// How far the new version has come.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The program must not change itself here.
    ByHand,
    Offered,
    /// So many percent are here.
    Coming(u8),
    /// Waits for a restart.
    Ready,
    /// Is taking the place of this one.
    Changing,
}

/// What to send with a message.
#[derive(Clone)]
pub enum Enclosure {
    File(PathBuf),
    /// A picture that has never been a file.
    Snapshot {
        name: String,
        png: Arc<[u8]>,
    },
    /// A voice note, which has never been a file either. The window never
    /// makes one of these: the program puts it into the message itself.
    Sound {
        name: String,
        ogg: Arc<[u8]>,
    },
}

/// Where a photo from a batch goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    Nowhere,
    Story(EventId),
    /// The number of an event that is made together with the batch.
    New(usize),
}

/// One of the batch, as the person wants it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chosen {
    /// See [`Shot::id`].
    pub shot: u64,
    pub to: Where,
    pub taken: Taken,
}

/// How it has to be. Whatever is the same already stays as it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PhotoChange {
    pub photo: EventId,
    pub story: Option<EventId>,
    pub taken: Taken,
}
/// How long a voice note may be. The window counts the time it shows, and
/// `aravan_media::note::LONGEST` is what actually stops the recording; a test
/// in the program keeps the two from drifting apart.
pub const LONGEST_NOTE: Duration = Duration::from_secs(300);

/// What a voice note says, as far as the window knows. Nobody else in the
/// group sees this: every computer reads the recording for itself.
///
/// A transcript is the text of a message like any other, so this has no
/// `Debug` either.
#[derive(Clone, PartialEq, Eq)]
pub enum Heard {
    /// Nobody has asked, or whoever asked changed their mind.
    No,
    /// Somebody is reading it out right now, and it takes minutes.
    Going,
    Said(String),
    /// There is nothing on this computer that can do it.
    Never,
    /// It was tried and it did not work.
    Failed,
}

/// What to do with the copy that was made.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// Answered with [`Update::Saved`].
    Stay,
    Show,
    Open,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Question {
    Invite,
    DeviceLink,
}

// They are told one by one, so their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Update {
    /// Not in a group yet, perhaps because something went wrong.
    Outside {
        trouble: Option<String>,
        /// There is a group here to go back to.
        has_group: bool,
    },
    /// Looking for friends to get in.
    Busy,
    /// Nothing works, and this is why.
    Broken(String),
    Group(Group),
    /// By channel. Channels without news are not here.
    Unread(HashMap<ChannelId, Unread>),
    /// Messages may have appeared or disappeared, load them again.
    Stale,
    Page {
        channel: ChannelId,
        messages: Vec<Message>,
        /// There is nothing before these.
        whole: bool,
        part: Part,
    },
    /// From new to old.
    Found {
        words: String,
        channel: Option<ChannelId>,
        messages: Vec<(ChannelId, Message)>,
        /// There are others before these.
        more: bool,
        /// Not the continuation of what was found before.
        first: bool,
    },
    Voice(Voice),
    /// How loud everyone in our room speaks, from 0 to 1. Comes many times in a
    /// second, but only while something changes.
    Loud(Vec<(DeviceId, f32)>),
    /// How strong our own voice is, from 0 to 1, also when it is below
    /// [`Sound::threshold`] and nobody hears it. `None` if the microphone is not
    /// open. Comes like [`Update::Loud`].
    Level(Option<f32>),
    Trial(Trial),
    Sound {
        chosen: Sound,
        key: TalkKey,
    },
    /// What a voice note says in words, or how far that has got.
    Heard {
        file: BlobHash,
        said: Heard,
    },
    /// Whether a voice note is being spoken right now. `false` comes when one
    /// could not begin, which is what happens while we sit in a room: the call
    /// holds the microphone there.
    Note(bool),
    /// The microphone is closed and what was said waits to be sent or thrown
    /// away. The length is final, so the window stops counting.
    NoteHeld(Duration),
    Devices(Devices),
    /// Empty where only the system may ask what to show.
    Screens(Vec<Exhibit>),
    /// Who watches our screen.
    Viewers(Vec<Viewer>),
    Film(Film),
    /// Only the friends who are played louder or quieter than they speak.
    Volumes(HashMap<UserId, f32>),
    /// Who is writing and where, without the person themselves.
    Typing(Vec<(ChannelId, UserId)>),
    Message {
        channel: ChannelId,
        message: Message,
        /// Otherwise something in it has changed.
        new: bool,
    },
    /// What has become of these files. Comes before the messages they are in.
    Files(Vec<(BlobHash, Delivery)>),
    /// The bytes of a picture, or nothing if it is not one. Friends have sent
    /// it, so it may be anything.
    Seen {
        picture: BlobHash,
        bytes: Option<Arc<[u8]>>,
    },
    /// The name of the folder where the copy is now.
    Saved {
        folder: String,
    },
    /// `None` if the group has none.
    Album(Option<Arc<Album>>),
    /// These have been looked at, and so many still have to be.
    Shots {
        shots: Vec<Shot>,
        left: usize,
    },
    Adding(Adding),
    /// Who of those that are online keeps this file, the person's other
    /// computer included.
    Keepers {
        file: BlobHash,
        by: Vec<UserId>,
    },
    /// Open this event of the album.
    ShowStory(EventId),
    StorySaved {
        folder: String,
        saved: usize,
        /// These are not here.
        absent: usize,
    },
    /// This file on the own disk is something else than its name says.
    Disguised {
        path: PathBuf,
        danger: &'static str,
    },
    Sent {
        draft: u64,
    },
    Failed {
        draft: Option<u64>,
        text: String,
    },
    /// Why [`Command::SetName`], [`Command::Wear`] or [`Command::Avatar`] has
    /// not worked.
    ProfileFailed(String),
    /// [`Command::ChangeRoles`] has worked, and the group has been told.
    RolesSaved,
    /// Or why it has not.
    RolesFailed(String),
    Secret(Question, String),
    /// Those that somebody can still come in with.
    Invites(Vec<Invite>),
    /// From old to new.
    Decisions {
        by: UserId,
        decisions: Vec<Decision>,
    },
    /// Of everyone who is online.
    Paths(Vec<Path>),
    Network(Check),
    Firewall(Firewall),
    Space(Space),
    /// Without a trouble, it is done.
    Sworn {
        trouble: Option<String>,
    },
    /// The 24 words, which are not written down yet.
    Words(String),
    /// The person has sat down in a voice room at another computer, so this one
    /// has left it.
    RoomTakenOver,
    /// Something a person should know about, but can go on.
    Trouble(String),
    /// Whether the program starts together with the computer.
    Autostart(bool),
    /// Open this channel.
    Show(ChannelId),
    /// The person's own picture to be behind the window.
    Picture(Arc<[u8]>),
    /// The looks that they have made.
    Sets(Vec<Set>),
    /// Of this program.
    Version(String),
    News(News),
}

/// What the firewall of this computer does when a friend writes to us first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Firewall {
    LetsIn,
    /// Somebody has forbidden it, most likely by accident.
    TurnsAway,
}

/// Which messages of a channel these are.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    /// The end of the channel.
    Last,
    /// They go right before this one.
    Older { before: OrderKey },
    /// They go right after this one. `last` if nothing is newer.
    Newer { after: OrderKey, last: bool },
    /// They are instead of those that are here.
    Around { message: EventId, last: bool },
}

/// What has come to a channel since it was read.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Unread {
    pub messages: usize,
    /// How many of them call the person or answer them.
    pub mentions: usize,
}

#[derive(Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub me: UserId,
    pub channels: Vec<Channel>,
    pub rooms: Vec<Room>,
    pub people: Vec<Person>,
    /// Those who were here once, and their names.
    pub gone: Vec<(UserId, String)>,
    pub standing: Standing,
    /// What the person at this computer may do.
    pub can: Rights,
    /// Those that the group has made for itself, from the oldest.
    pub roles: Vec<(RoleId, RoleCard)>,
    /// What everybody may do.
    pub everyone: Rights,
    /// Whoever has created the group.
    pub founder: Option<UserId>,
    /// Those of the person: this one, then the others from the oldest.
    pub computers: Vec<Computer>,
}

impl Group {
    pub fn may(&self, right: Right) -> bool {
        self.can.has(right)
    }

    /// Whoever is refused by their friends may still be in the group: the news
    /// about them has not reached everyone.
    pub fn is_heard(&self) -> bool {
        matches!(self.standing, Standing::Member | Standing::Unwelcome)
    }

    pub fn person(&self, id: UserId) -> Option<&Person> {
        self.people.iter().find(|person| person.id == id)
    }

    pub fn card(&self, role: RoleId) -> Option<&RoleCard> {
        let mut roles = self.roles.iter();
        roles.find(|(own, _)| *own == role).map(|(_, card)| card)
    }

    /// Also of those who are not here any more.
    pub fn name_of(&self, id: UserId) -> SharedString {
        let here = self.person(id).map(|person| &person.name);
        let gone = self.gone.iter().find(|(gone, _)| *gone == id);
        let name = here.or(gone.map(|(_, name)| name));
        name.map_or(UNKNOWN.into(), |name| name.clone().into())
    }
}

#[derive(Clone, PartialEq)]
pub struct Computer {
    pub device: DeviceId,
    /// `None` until it has said it.
    pub name: Option<String>,
    pub added_ms: u64,
    pub is_this: bool,
    pub is_online: bool,
}

/// What has become of the other computers of somebody who comes in with their
/// 24 words.
#[derive(Clone, Copy, PartialEq)]
pub enum Others {
    Kept,
    /// Stolen or broken, so nobody listens to them any more.
    Gone,
}

/// What this computer is in the group.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Standing {
    Member,
    /// Hears everything, and nobody hears it.
    Suspended,
    /// The person is in the group, and this computer is not.
    CutOff,
    Out,
    /// Friends do not talk to this computer. Most likely the person was
    /// removed: nobody tells them.
    Unwelcome,
}

/// What a person decides about themselves.
#[derive(Clone, Copy, PartialEq)]
pub enum Deed {
    StepDown,
    Leave,
    /// One of the person's own computers.
    CutOff(DeviceId),
    /// It was made in their name on another computer.
    Disown(EventId),
}

/// Somebody can come in with it.
#[derive(Clone, PartialEq)]
pub struct Invite {
    pub id: EventId,
    pub by: UserId,
    pub left_ms: u64,
}

/// How one of the friends who are online is connected with us.
#[derive(Clone, PartialEq)]
pub struct Path {
    pub user: UserId,
    /// Without a relay in between.
    pub direct: bool,
    pub rtt_ms: Option<u32>,
}

/// What this computer looks like from the internet.
#[derive(Clone, PartialEq)]
pub struct Check {
    pub verdict: String,
    pub about: String,
    /// It could keep the history of the group for everybody.
    pub fits_a_node: bool,
    /// What it is and how much, for those who understand.
    pub details: Vec<(String, String)>,
}

/// What files take on this computer, in bytes.
#[derive(Clone, Copy, PartialEq)]
pub struct Space {
    /// Without the album.
    pub taken: u64,
    /// More than that is taken only by one's own files and by those that were
    /// asked for a moment ago.
    pub limit: u64,
    pub automatic: Automatic,
    /// Photos lose the place where they were taken before friends get them.
    pub washes: bool,
    pub album: AlbumSpace,
}

/// The album is not counted in the limit for the chat.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct AlbumSpace {
    pub taken: u64,
    /// So many originals are still on their way.
    pub coming: usize,
    /// The disk is almost full, so they do not come.
    pub is_tight: bool,
    /// Otherwise only the small copies stay.
    pub originals: bool,
}

/// Which files of the friends come without being asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Automatic {
    Nothing,
    Pictures,
    /// Everything that is small and not dangerous.
    Small,
}

/// Of an admin about somebody else, such as a removal.
#[derive(Clone, PartialEq)]
pub struct Decision {
    pub id: EventId,
    pub ago_ms: u64,
    pub what: String,
}

/// Events of the friends and what they have photographed there.
#[derive(Clone, PartialEq)]
pub struct Album {
    /// It is a channel for whatever has to do with reading.
    pub channel: ChannelId,
    pub muted: bool,
    /// Whoever has made it.
    pub author: UserId,
    /// In the order they were made.
    pub stories: Vec<Story>,
    /// In the order they were added.
    pub photos: Vec<Photo>,
    /// So many of our photos are in an album that nobody sees: somebody else
    /// has made theirs a moment earlier.
    pub strays: usize,
    /// The disk is almost full, so the originals do not come.
    pub is_tight: bool,
}

#[derive(Clone, PartialEq)]
pub struct Story {
    pub id: EventId,
    pub author: UserId,
    /// The numbers in it may be anything.
    pub card: StoryCard,
    /// Somebody has chosen it instead of the usual one.
    pub cover: Option<Cover>,
    pub made_ms: u64,
}

/// A picture that is made by [`crate::crop`].
#[derive(Clone, PartialEq)]
pub struct NewCover {
    pub picture: Vec<u8>,
    /// The photo of the album that it is cut out of.
    pub photo: Option<EventId>,
}

/// A photo or a video.
#[derive(Clone, PartialEq)]
pub struct Photo {
    pub id: EventId,
    pub author: UserId,
    pub added_ms: u64,
    /// One of the events of the album, or none.
    pub story: Option<EventId>,
    pub file: File,
    pub taken: Taken,
    /// How long a video is.
    pub seconds: Option<u32>,
    /// The same photo in the same event once more, and who has added it.
    pub copies: Vec<(EventId, UserId)>,
}

/// What may go to the album.
#[derive(Clone, PartialEq)]
pub struct Shot {
    /// Larger than those before it.
    pub id: u64,
    pub name: String,
    /// Why it cannot go there.
    pub trouble: Option<String>,
    pub taken: Taken,
    pub seconds: Option<u32>,
    pub plays: bool,
    pub preview: Option<Arc<[u8]>>,
    pub pixels: Option<(u32, u32)>,
}

/// How far the batches have come that are on their way to the album.
#[derive(Clone, PartialEq, Default)]
pub struct Adding {
    pub all: usize,
    pub done: usize,
    pub failed: usize,
    /// Why, each reason once.
    pub troubles: Vec<String>,
}

impl Adding {
    pub fn is_over(&self) -> bool {
        self.done + self.failed >= self.all
    }
}

#[derive(Clone, PartialEq)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    /// The numbers in it may be anything.
    pub look: ChannelLook,
    pub muted: bool,
}

/// Where friends talk.
#[derive(Clone, PartialEq)]
pub struct Room {
    pub id: ChannelId,
    pub name: String,
    pub look: ChannelLook,
}

/// Who is in the voice rooms.
#[derive(Clone, PartialEq)]
pub struct Voice {
    /// This computer.
    pub device: DeviceId,
    pub muted: bool,
    pub deaf: bool,
    pub seats: Vec<Seat>,
}

impl Voice {
    /// The person may sit in another room with another computer.
    pub fn own(&self) -> Option<&Seat> {
        self.seats.iter().find(|seat| seat.device == self.device)
    }
}

#[derive(Clone, PartialEq)]
pub struct Seat {
    pub room: ChannelId,
    pub user: UserId,
    pub device: DeviceId,
    pub muted: bool,
    pub deaf: bool,
    /// Their screen can be watched.
    pub shows: Option<Shows>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Shows {
    /// Together with what their computer plays.
    pub sound: bool,
}

/// The person listens to themselves.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Trial {
    #[default]
    Off,
    /// The microphone is not open yet: a headset takes a while.
    Waking,
    /// So many seconds are left.
    Speak(u8),
    Listen,
    /// It is over, and friends would not have heard anything.
    Unheard,
}

#[derive(Clone, PartialEq)]
pub struct Sound {
    /// Remove what the speakers play from the microphone.
    pub echo: bool,
    pub noise: bool,
    /// Make a quiet voice louder.
    pub gain: bool,
    /// Better sound without any of the above.
    pub music: bool,
    /// The microphone works only while a key or the button is held.
    pub hold_to_talk: bool,
    /// How loud friends hear the microphone, in percent. One of
    /// [`Sound::VOLUMES`].
    pub volume: u32,
    /// Nobody hears what is quieter than this, in percent of the whole
    /// [`Update::Level`]. Does nothing to [`Sound::music`].
    pub threshold: u32,
    /// `None` is the device that the system uses.
    pub microphone: Option<String>,
    pub speakers: Option<String>,
    /// So many pictures of the own screen are shown in a second.
    pub fps: u32,
}

/// Only what the person has touched: the settings that the window knows may be
/// older than what was chosen a moment ago.
#[derive(Clone, PartialEq)]
pub enum SoundChange {
    Echo(bool),
    Noise(bool),
    Gain(bool),
    Music(bool),
    HoldToTalk(bool),
    Volume(u32),
    Threshold(u32),
    Microphone(Option<String>),
    Speakers(Option<String>),
    Fps(u32),
}

impl Sound {
    /// At nothing nobody would hear the person.
    pub const VOLUMES: RangeInclusive<u32> = 10..=200;

    pub fn change(&mut self, change: SoundChange) {
        match change {
            SoundChange::Echo(on) => self.echo = on,
            SoundChange::Noise(on) => self.noise = on,
            SoundChange::Gain(on) => self.gain = on,
            SoundChange::Music(on) => self.music = on,
            SoundChange::HoldToTalk(on) => self.hold_to_talk = on,
            SoundChange::Volume(percent) => self.volume = percent,
            SoundChange::Threshold(percent) => self.threshold = percent,
            SoundChange::Microphone(name) => self.microphone = name,
            SoundChange::Speakers(name) => self.speakers = name,
            SoundChange::Fps(fps) => self.fps = fps,
        }
    }
}

#[derive(Clone, PartialEq, Default)]
pub struct Devices {
    pub microphones: Vec<String>,
    pub speakers: Vec<String>,
}

#[derive(Clone, PartialEq)]
pub enum TalkKey {
    /// This system does not tell about keys pressed in other windows.
    Impossible,
    Unset,
    /// The person is about to press it.
    Waiting,
    Named(String),
}

/// A screen or a window that can be shown.
#[derive(Clone, PartialEq)]
pub struct Exhibit {
    pub is_window: bool,
    pub title: String,
    pub app: Option<String>,
    pub pixels: (u32, u32),
}

#[derive(Clone, PartialEq)]
pub struct Viewer {
    pub user: UserId,
    /// Nothing until the first picture is on its way.
    pub picture: Option<Quality>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Quality {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// The screen of a friend.
pub struct Film {
    pub of: DeviceId,
    /// Only the last picture waits here. The other end is gone when there is
    /// nothing more to see.
    pub pictures: watch::Receiver<Option<Arc<RenderImage>>>,
}

impl Film {
    /// Four bytes for every point, as the graphics card wants them.
    pub fn picture(width: u32, height: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
        let picture = RgbaImage::from_raw(width, height, bgra)?;
        Some(Arc::new(RenderImage::new(smallvec![Frame::new(picture)])))
    }
}

#[derive(Clone, PartialEq)]
pub struct Person {
    pub id: UserId,
    pub name: String,
    pub role: Role,
    /// The person at this computer may decide about them.
    pub is_under_us: bool,
    pub suspended: bool,
    pub online: bool,
    pub avatar: Option<Avatar>,
    /// `None` until they choose something. It comes from a friend, so the
    /// numbers in it may be anything.
    pub look: Option<Look>,
}

impl Person {
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum RoleChange {
    Create {
        card: RoleCard,
        holders: Vec<UserId>,
    },
    Edit {
        /// `None` is what everybody may do. Only the rights count then.
        role: Option<RoleId>,
        card: RoleCard,
    },
    /// Whoever had it becomes a plain friend.
    Delete(RoleId),
    Give {
        user: UserId,
        role: Role,
    },
}

#[derive(Clone, PartialEq)]
pub struct Avatar {
    pub hash: BlobHash,
    /// As a friend has sent it, so it may be anything.
    pub data: Arc<[u8]>,
}

#[derive(Clone, PartialEq)]
pub struct Message {
    pub id: EventId,
    pub author: UserId,
    pub at: Hlc,
    /// `None` if the message was deleted.
    pub text: Option<String>,
    pub edited: bool,
    pub reply: Option<Reply>,
    pub files: Vec<File>,
    /// In the order they have appeared.
    pub reactions: Vec<Reaction>,
    /// Where in the text friends are called by name, with the `@`.
    pub names: Vec<Range<usize>>,
    /// It calls the person or answers them.
    pub to_me: bool,
}

#[derive(Clone, PartialEq)]
pub struct File {
    pub hash: BlobHash,
    /// Safe to save it with.
    pub name: String,
    pub size: u64,
    /// Only for pictures and films, whether they are here or not.
    pub picture: Option<Shape>,
    /// Why it has to be opened with care.
    pub danger: Option<&'static str>,
    /// Its name hides the danger.
    pub pretends: bool,
    /// By an admin: nobody keeps it any more.
    pub blocked: bool,
    /// A voice note, which can be read as well as listened to. See
    /// [`Command::Hear`].
    pub voice: bool,
}

impl File {
    pub fn plays(&self) -> bool {
        self.picture.is_some_and(|shape| shape.plays)
    }
}

/// What is known about a picture before it is here. All of it by the word of
/// the sender.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    /// The smaller one that comes together with it.
    pub preview: Option<BlobHash>,
    pub pixels: Option<(u32, u32)>,
    /// It is a film.
    pub plays: bool,
}

/// Where a file is right now.
#[derive(Clone, Copy, PartialEq)]
pub enum Delivery {
    /// Only comes if the person asks for it.
    Absent,
    /// Comes as soon as someone who has it is online.
    Waiting,
    /// So many bytes are here already.
    Coming(u64),
    Here,
}

#[derive(Clone, PartialEq)]
pub struct Reaction {
    pub emoji: String,
    pub by: Vec<UserId>,
}

#[derive(Clone, PartialEq)]
pub struct Reply {
    pub to: EventId,
    /// `None` if we do not have that message.
    pub author: Option<UserId>,
    pub text: Option<String>,
}

impl Message {
    pub fn order(&self) -> OrderKey {
        (self.at, self.id)
    }
}
