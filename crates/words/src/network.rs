//! How the internet at home is doing, for people who do not know what a NAT is.

use aravan_core::net::{Reach, Surroundings};

pub struct Network {
    pub verdict: &'static str,
    pub about: &'static str,
    /// It could keep the history of the group for everybody.
    pub fits_a_node: bool,
    pub details: Vec<(&'static str, String)>,
}

pub fn network(around: &Surroundings) -> Network {
    let (verdict, about) = match around.reach {
        Reach::Open => (
            "Интернет открытый",
            "Друзья соединяются с этим компьютером напрямую, какой бы ни был интернет у них.",
        ),
        Reach::Usual => (
            "Обычный домашний интернет",
            "Напрямую получится почти со всеми. Если у друга строгий роутер, это может занять \
             несколько секунд, а пока вас соединяет ретранслятор.",
        ),
        Reach::Strict => (
            "Роутер строгий",
            "Соединиться напрямую труднее: программа угадывает, где роутер откроет дверь, и \
             пробует несколько минут после встречи с другом. Не вышло — останется ретранслятор. \
             Сообщения и голос через него работают как обычно, а показ экрана может \
             подтормаживать. Если роутер свой, помогает включить в нём UPnP.",
        ),
        Reach::Blocked => (
            "Сеть пускает только на сайты",
            "Так бывает на работе и в общежитии. Всё пойдёт через ретранслятор: сообщения и голос \
             работают, а показ экрана будет хуже.",
        ),
        Reach::Unknown => (
            "Проверить не вышло",
            "Никто не ответил. Похоже, интернета сейчас нет.",
        ),
    };
    let mut details = vec![];
    if around.reach != Reach::Unknown {
        let address = around.address.map(|address| address.to_string());
        let relay = around.relay_ms.map(|ms| format!("{ms} мс"));
        let has_ipv6 = if around.has_ipv6 {
            "есть"
        } else {
            "нет"
        };
        details.extend(address.map(|address| ("Адрес в интернете", address)));
        details.push(("IPv6", has_ipv6.into()));
        details.extend(relay.map(|ms| ("До ближайшего ретранслятора", ms)));
    }
    Network {
        verdict,
        about,
        fits_a_node: around.reach == Reach::Open,
        details,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_in_words() {
        let around = Surroundings {
            reach: Reach::Open,
            address: Some([203, 0, 113, 7].into()),
            has_ipv6: true,
            relay_ms: Some(43),
        };
        let open = network(&around);
        assert!(open.fits_a_node);
        let details = [
            ("Адрес в интернете", "203.0.113.7".into()),
            ("IPv6", "есть".into()),
            ("До ближайшего ретранслятора", "43 мс".into()),
        ];
        assert_eq!(open.details, details);

        let nothing = network(&Surroundings {
            reach: Reach::Unknown,
            address: None,
            has_ipv6: false,
            relay_ms: None,
        });
        assert!(!nothing.fits_a_node);
        assert_eq!(nothing.details, []);
    }
}
