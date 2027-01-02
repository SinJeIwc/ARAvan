//! What the person has asked for.

use aravan_core::{Core, CoreError, Others};
use aravan_protocol::ChannelKind;
use aravan_ui::link::{self, Command, NewCover, Question, Update};
use aravan_ui::words;
use aravan_words::explain;

use super::cinema::How;
use super::porter::{Asker, Parcel};
use super::{State, Worker, album, copy, files, household};

impl Worker {
    pub(super) async fn obey(&mut self, command: Command) {
        // These do not need a group.
        match command {
            Command::Autostart(on) => {
                if self.autostart.set(on).is_err() {
                    self.tell(Update::Trouble(words::AUTOSTART_FAILED.into()));
                }
                return self.tell_autostart();
            }
            Command::Taste(taste) => return self.taste.put(taste),
            Command::Sets(sets) => {
                if self.taste.write_sets(&sets).is_err() {
                    self.tell(Update::Trouble(words::look::NOT_KEPT.into()));
                }
                return;
            }
            Command::Picture(picture) => {
                if self.taste.hang(&picture).is_err() {
                    self.tell(Update::Trouble(words::look::PICTURE_NOT_KEPT.into()));
                }
                return self.tell(Update::Picture(picture.into()));
            }
            Command::Monitor(fps) => return self.set_monitor(fps),
            Command::FetchNews => return self.fetch_the_version(),
            Command::AskFirewall => return self.look_at_the_firewall(),
            Command::PassFirewall => return self.pass_the_firewall(),
            Command::Restart => return self.put_on_the_version(),
            Command::ReleasePage => return self.show_the_release(),
            _ => {}
        }
        let draft = match &command {
            // Those with files are answered when the files have been copied.
            Command::Send { draft, files, .. } if files.is_empty() => Some(*draft),
            Command::Edit { draft, .. } => Some(*draft),
            _ => None,
        };
        let is_profile = matches!(
            command,
            Command::SetName(_) | Command::Wear(_) | Command::Avatar(_)
        );
        let is_about_roles = matches!(command, Command::ChangeRoles(_));
        match self.carry_out(command).await {
            Ok(()) => {
                if let Some(draft) = draft {
                    self.tell(Update::Sent { draft });
                }
            }
            Err(e) if is_profile => self.tell(Update::ProfileFailed(explain(&e))),
            Err(e) if is_about_roles => self.tell(Update::RolesFailed(explain(&e))),
            Err(e) => self.tell(Update::Failed {
                draft,
                text: explain(&e),
            }),
        }
    }

    async fn carry_out(&mut self, command: Command) -> Result<(), CoreError> {
        let Some(core) = self.core() else {
            self.get_in(command);
            return Ok(());
        };
        match command {
            Command::Create { .. } | Command::Join { .. } | Command::Recover { .. } => {
                return Err(CoreError::AlreadyInGroup);
            }
            // Work outside of a group too, so they have been done already.
            Command::Autostart(_)
            | Command::Taste(_)
            | Command::Sets(_)
            | Command::Picture(_)
            | Command::Monitor(_)
            | Command::FetchNews
            | Command::AskFirewall
            | Command::PassFirewall
            | Command::Restart
            | Command::ReleasePage => {}
            Command::Look(channel) => {
                self.seen = channel;
                if let Some(channel) = channel {
                    core.mark_read(channel).await?;
                    self.count_unread(&core).await?;
                }
            }
            Command::Load { channel, count } => self.last_page(&core, channel, count).await?,
            Command::Older { channel, before } => self.older_page(&core, channel, before).await?,
            Command::Newer { channel, after } => self.newer_page(&core, channel, after).await?,
            Command::Around { channel, message } => {
                self.page_around(&core, channel, message).await?;
            }
            Command::Search {
                words,
                channel,
                before,
            } => self.search(&core, words, channel, before).await?,
            Command::Typing(channel) => core.typing(channel),
            Command::Mute { channel, muted } => {
                core.mute(channel, muted).await?;
                self.tell_group().await;
            }
            Command::Send {
                draft,
                channel,
                text,
                reply_to,
                files,
            } => {
                if files.is_empty() {
                    core.send(channel, &text, reply_to).await?;
                    return Ok(());
                }
                let parcel = Parcel {
                    draft,
                    channel,
                    text,
                    reply_to,
                    files,
                };
                self.porter.send(core, parcel, self.asker());
            }
            Command::Record => self.start_a_note(&core).await,
            Command::SendNote {
                draft,
                channel,
                reply_to,
            } => self.send_a_note(&core, draft, channel, reply_to).await,
            Command::HoldNote => self.hold_a_note(&core).await,
            Command::DropNote => self.drop_a_note(&core),
            Command::Hear(file) => self.hear_out(&core, file),
            Command::StopHearing(file) => self.stop_hearing(file),
            Command::Edit { id, text, .. } => core.edit(id, &text).await?,
            Command::Delete(id) => core.delete(id).await?,
            Command::React {
                message,
                emoji,
                put,
            } => core.react(message, &emoji, put).await?,
            Command::Fetch(file) => self.fetch(&core, file).await?,
            Command::Take(file) => self.take(&core, file).await?,
            Command::Stop(file) => self.stop_file(&core, file).await?,
            Command::LookInside(path) => self.porter.look_inside(path, self.asker()),
            Command::See(picture) => self.see(&core, picture).await?,
            Command::Save {
                file,
                name,
                folder,
                then,
            } => {
                let file = files::named(file, name);
                self.porter.save(core, file, folder, then, self.asker());
            }
            Command::Check(file) => self.porter.check(core, file, self.asker()),
            Command::Block(file) => core.block_file(file).await?,
            Command::AddChannel {
                name,
                for_voice: false,
                look,
            } => {
                let channel = core.add_channel(&name, ChannelKind::Text, look).await?;
                self.tell_group().await;
                self.tell(Update::Show(channel));
            }
            Command::AddChannel { name, look, .. } => {
                core.add_channel(&name, ChannelKind::Voice, look).await?;
                self.tell_group().await;
            }
            Command::ChangeChannel {
                channel,
                name,
                look,
            } => core.change_channel(channel, &name, look).await?,
            Command::DeleteChannel(channel) => core.delete_channel(channel).await?,
            Command::MakeStories => {
                let channel = core.create_stories().await?;
                self.tell_album(&core).await;
                self.tell(Update::Show(channel));
            }
            Command::AddStory(card) => self.add_story(&core, card).await?,
            Command::ChangeStory { story, card } => core.change_story(story, card).await?,
            Command::DeleteStory(story) => core.delete_story(story).await?,
            Command::SetCover { story, cover } => match cover {
                Some(NewCover { picture, photo }) => core.set_cover(story, picture, photo).await?,
                None => core.drop_cover(story).await?,
            },
            Command::Examine(paths) => self.examine(&core, paths),
            Command::ExamineFile { file, name } => self.examine_file(&core, file, name),
            Command::ForgetShots => self.gallery.forget_shots(),
            Command::AddShots {
                stories,
                shots,
                wash,
            } => self.add_shots(core, stories, shots, wash),
            Command::ChangePhotos(changes) => album::change_photos(&core, changes).await?,
            Command::DeletePhotos(photos) => album::delete_photos(&core, photos).await?,
            Command::Keep(file) => album::keep(&core, file).await?,
            Command::AskKeepers(file) => self.ask_keepers(core, file),
            Command::SaveStory { story, folder } => self.save_story(core, story, folder).await?,
            Command::GatherStrays => {
                core.gather_strays().await?;
            }
            Command::KeepOriginals(is) => self.keep_originals(&core, is).await?,
            Command::Wash(washes) => {
                core.set_washes(washes).await?;
                self.tell_space(&core).await?;
            }
            Command::SetName(name) => core.set_name(&name).await?,
            Command::RenameGroup(name) => core.rename_group(&name).await?,
            Command::Enter(room) => self.enter_the_room(core, room),
            Command::Leave => self.leave_the_room(core),
            Command::Hush { muted, deaf } => self.hush(&core, muted, deaf).await?,
            Command::Sound(sound) => self.change_sound(core, sound),
            Command::BeginTrial => self.begin_trial(core),
            Command::ListenToTrial => self.listen_to_trial(&core),
            Command::EndTrial => self.end_trial(core),
            Command::AskDevices => self.look_for_devices(core),
            Command::AskPaths => self.tell_paths(&core).await?,
            Command::CheckNetwork => self.check_network(core),
            Command::AskSpace => self.tell_space(&core).await?,
            Command::GiveSpace(bytes) => {
                core.set_file_limit(bytes).await?;
                self.tell_space(&core).await?;
            }
            Command::LoadByItself(what) => self.load_by_itself(&core, what).await?,
            Command::SaveDiary => {
                let data = self.config.data_dir.clone();
                self.porter.save_diary(core, data, self.asker());
            }
            Command::ChooseKey(wants) => self.choose_the_key(&core, wants).await?,
            Command::Talk(is_held) => self.hold_the_button(&core, is_held),
            Command::Volume { friend, volume } => core.set_volume(friend, volume).await?,
            Command::Screens => self.look_for_screens(core),
            Command::ShowScreen {
                which,
                sharp,
                lines,
                fps,
                sound,
            } => {
                let how = How {
                    sharp,
                    lines,
                    fps,
                    sound,
                };
                self.show_screen(core, which, how)?;
            }
            Command::StopScreen => self.stop_screen(core),
            Command::Watch(whom) => self.watch(core, whom),
            Command::WatchVolume(volume) => self.set_film_volume(volume),
            Command::Avatar(picture) => core.set_avatar(picture).await?,
            Command::Wear(look) => core.set_look(look).await?,
            Command::GiveRole { user, role } => core.set_role(user, role).await?,
            Command::ChangeRoles(changes) => {
                let changes = changes.into_iter().map(household::role_change);
                core.change_roles(changes.collect()).await?;
                // The window compares what it has asked for with the group.
                self.tell_group().await;
                self.tell(Update::RolesSaved);
            }
            Command::Suspend { user, suspended } => core.suspend(user, suspended).await?,
            Command::Remove(user) => core.remove(user).await?,
            Command::AskInvites => self.tell_invites(&core).await?,
            Command::CancelInvite(invite) => {
                core.cancel_invite(invite).await?;
                self.tell_invites(&core).await?;
            }
            Command::AskDecisions(by) => self.tell_decisions(&core, by).await?,
            Command::Disown { by, decision } => {
                household::disown(&core, by, decision, None).await?;
            }
            Command::Swear { deed, words } => self.swear(&core, deed, &words).await,
            Command::StartOver => {
                drop(core);
                self.start_over().await;
            }
            // Nobody has left.
            Command::GoBack => {}
            Command::Ask(question) => {
                let answer = match question {
                    Question::Invite => core.invite().await?,
                    Question::DeviceLink => core.device_link().await?,
                };
                self.tell(Update::Secret(question, answer));
            }
            Command::WordsSeen { written: true } => core.forget_phrase()?,
            Command::WordsSeen { written: false } => self.words_wait = true,
        }
        Ok(())
    }

    pub(super) fn asker(&self) -> Asker {
        self.window.as_ref().map(|window| window.updates.clone())
    }

    /// Looking for friends takes a while, so it goes on by itself.
    fn get_in(&mut self, command: Command) {
        if !matches!(self.state, State::Outside(_)) {
            return;
        }
        let config = copy(&self.config);
        // The person has decided to go on without the group that is here.
        let instead = self.has_group;
        match command {
            Command::Create { group, name } => {
                self.entering.spawn(async move {
                    match instead {
                        true => Core::create_instead(config, &group, &name).await,
                        false => Core::create(config, &group, &name).await,
                    }
                });
            }
            Command::Join { link, name } => {
                self.entering.spawn(async move {
                    match instead {
                        true => Core::join_instead(config, &link, &name).await,
                        false => Core::join(config, &link, &name).await,
                    }
                });
            }
            Command::GoBack => {
                let open = async move { Core::open(config).await?.ok_or(CoreError::Unknown) };
                self.entering.spawn(open);
            }
            Command::Recover {
                phrase,
                link,
                others,
            } => {
                let others = match others {
                    link::Others::Kept => Others::Kept,
                    link::Others::Gone => Others::Gone,
                };
                let recover = async move { Core::recover(config, &phrase, &link, others).await };
                self.entering.spawn(recover);
            }
            _ => return,
        }
        self.state = State::Entering;
        self.tell(Update::Busy);
    }
}
