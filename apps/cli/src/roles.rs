//! Who may do what.

use aravan_core::CoreError;
use aravan_core::journal::{RoleChange, Roles};
use aravan_core::view::Person;
use aravan_protocol::{Right, Rights, Role};

use crate::chat::Chat;

const ADMIN: &str = "админ";

/// Stories are not here yet, so nobody has to know of that right.
const RIGHTS: [(Right, &str); 6] = [
    (Right::NameGroup, "менять название группы"),
    (Right::MakePlaces, "создавать и менять каналы"),
    (Right::DropPlaces, "удалять каналы"),
    (Right::Invite, "приглашать друзей"),
    (Right::Clean, "удалять чужие сообщения"),
    (Right::BlockFiles, "запрещать файлы"),
];

impl Chat<'_> {
    /// Whether this was a command about roles.
    pub async fn enter_roles(&mut self, line: &str) -> Result<bool, CoreError> {
        match line.split_once(' ') {
            None if line == "/roles" => self.show_roles().await?,
            Some(("/role", what)) => self.give_role(what.trim()).await?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    async fn show_roles(&self) -> Result<(), CoreError> {
        let roles = self.core.roles().await?;
        println!("  Админ: можно всё");
        for (_, card) in &roles.own {
            println!("  {}: {}", card.name, allowed(card.rights));
        }
        println!("  Все друзья: {}", allowed(roles.everyone));
        Ok(())
    }

    /// The name of a friend and then of a role. Without a role theirs is taken
    /// back.
    async fn give_role(&self, what: &str) -> Result<(), CoreError> {
        let (people, roles) = (self.core.people().await?, self.core.roles().await?);
        let Some((person, name)) = split_name(&people, what) else {
            println!("Такого человека нет. Все имена покажет /people.");
            return Ok(());
        };
        let Some(role) = find_role(&roles, name) else {
            println!("Такой роли нет. Все роли покажет /roles.");
            return Ok(());
        };
        let user = person.user;
        let give = RoleChange::Give { user, role };
        self.core.change_roles(vec![give]).await?;
        println!("Готово.");
        Ok(())
    }
}

/// How the role of this person is called, if there is anything to say.
pub fn role_of(person: &Person, roles: &Roles) -> Option<String> {
    match person.role {
        Role::Admin => Some(ADMIN.into()),
        Role::Member => None,
        Role::Own(role) => {
            let card = roles.own.iter().find(|(id, _)| *id == role);
            card.map(|(_, card)| card.name.clone())
        }
    }
}

fn allowed(rights: Rights) -> String {
    let given = RIGHTS.iter().filter(|(right, _)| rights.has(*right));
    let given: Vec<_> = given.map(|(_, name)| *name).collect();
    match given.is_empty() {
        true => "только писать, говорить и слать файлы".into(),
        false => given.join(", "),
    }
}

/// Names may have spaces in them and begin like another name.
fn split_name<'a>(people: &'a [Person], what: &'a str) -> Option<(&'a Person, &'a str)> {
    let rest = |person: &Person| {
        let rest = what.strip_prefix(&person.name)?;
        (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
    };
    let fit = people
        .iter()
        .filter_map(|person| Some((person, rest(person)?)));
    fit.min_by_key(|(_, rest)| rest.len())
}

fn find_role(roles: &Roles, name: &str) -> Option<Role> {
    match name {
        "" => Some(Role::Member),
        ADMIN => Some(Role::Admin),
        name => {
            let found = roles.own.iter().find(|(_, card)| card.name == name);
            found.map(|(role, _)| Role::Own(*role))
        }
    }
}
