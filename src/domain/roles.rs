use gettextrs::gettext;

use crate::matrix::power::Role;

pub(crate) fn label(role: Role) -> String {
    match role {
        Role::Owner => gettext("Owner"),
        Role::Admin => gettext("Admin"),
        Role::Moderator => gettext("Moderator"),
        Role::Member => gettext("Member"),
        Role::Muted => gettext("Muted"),
        Role::Level(level) => level.to_string(),
    }
}

pub(crate) fn badge(role: Role) -> String {
    match role {
        Role::Member | Role::Level(_) => String::new(),
        other => label(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_role_has_name() {
        assert_eq!(label(Role::Owner), "Owner");
        assert_eq!(label(Role::Admin), "Admin");
        assert_eq!(label(Role::Moderator), "Moderator");
        assert_eq!(label(Role::Member), "Member");
        assert_eq!(label(Role::Muted), "Muted");
        assert_eq!(label(Role::Level(-5)), "-5");
    }

    #[test]
    fn only_power_mute_have_badge() {
        assert_eq!(badge(Role::Owner), "Owner");
        assert_eq!(badge(Role::Muted), "Muted");
        assert_eq!(badge(Role::Moderator), "Moderator");
        assert_eq!(badge(Role::Member), "");
        assert_eq!(badge(Role::Level(10)), "");
    }
}
