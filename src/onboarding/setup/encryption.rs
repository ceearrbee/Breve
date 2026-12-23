use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::ui::{clamp, column, heading, task_row};
use super::OnboardingSetup;
use crate::matrix::RecoveryAffordance;

impl OnboardingSetup {
    pub(super) fn encryption_page(&self) -> gtk::Widget {
        let verified = self.device_verified();
        let affordance = self.affordance();
        let page = column(16);

        let icon = gtk::Image::builder()
            .icon_name(if verified {
                "security-high-symbolic"
            } else {
                "channel-secure-symbolic"
            })
            .pixel_size(40)
            .build();
        let halo = adw::Bin::builder()
            .halign(gtk::Align::Center)
            .css_classes(if verified {
                vec!["setup-encryption-halo", "verified"]
            } else {
                vec!["setup-encryption-halo"]
            })
            .child(&icon)
            .build();
        page.append(&halo);

        let turn_on = verified && affordance == RecoveryAffordance::Create;
        page.append(&heading(&if turn_on {
            gettext("Turn On Recovery")
        } else if verified {
            gettext("This Device Is Verified")
        } else {
            gettext("Verify This Device")
        }));
        let body = if turn_on {
            Some(crate::security::recovery_reason())
        } else if self.encryption_done() {
            Some(gettext(
                "Your encrypted messages and recovery keys are ready on this device.",
            ))
        } else if verified {
            None
        } else {
            Some(gettext(
                "Verification unlocks encrypted history and lets others trust this device.",
            ))
        };
        if let Some(body) = body {
            page.append(&centered(&body, &["dim-label"]));
        }
        if self.encryption_done() {
            return clamp(&page, 520);
        }

        if turn_on {
            let button = gtk::Button::builder()
                .label(gettext("Turn On Recovery…"))
                .halign(gtk::Align::Center)
                .css_classes(["pill", "suggested-action"])
                .build();
            button.connect_clicked(weak!(self as setup, move |button| setup
                .turn_on_recovery(button.upcast_ref())));
            page.append(&button);
        } else {
            let list = crate::support::widgets::boxed_list();
            if !verified {
                list.append(&self.other_device_row());
            }
            list.append(&self.recovery_row(affordance));
            page.append(&list);
        }
        if affordance != RecoveryAffordance::Checking {
            page.append(&centered(
                &gettext("You can also do this later on the Encryption page in Settings."),
                &["caption", "dim-label"],
            ));
        }
        clamp(&page, 540)
    }

    fn other_device_row(&self) -> adw::ActionRow {
        let row = task_row(
            &gettext("Verify with Another Device"),
            &gettext("Compare a code or emoji with another signed-in device"),
            weak!(self as setup, move |row| {
                if let Some(window) = setup.imp().window.upgrade() {
                    row.set_sensitive(false);
                    window
                        .roster_view()
                        .verify_with_another_device(weak!(row, move || row.set_sensitive(true)));
                }
            }),
        );
        if let Some(client) = self.client() {
            crate::support::widgets::on_tokio_ok(
                &row,
                async move { crate::matrix::may_have_other_device(&client).await },
                gtk::prelude::WidgetExt::set_visible,
            );
        }
        row
    }

    fn recovery_row(&self, affordance: RecoveryAffordance) -> adw::ActionRow {
        match affordance {
            RecoveryAffordance::None | RecoveryAffordance::Unlock => task_row(
                &gettext("Unlock with your recovery key"),
                &gettext("Enter your recovery key to restore encrypted history"),
                weak!(self as setup, move |_| {
                    if let Some(window) = setup.imp().window.upgrade() {
                        window.roster_view().prompt_recovery();
                    }
                }),
            ),
            RecoveryAffordance::Create => task_row(
                &gettext("Turn On Recovery"),
                &crate::security::recovery_reason(),
                weak!(self as setup, move |row| setup
                    .turn_on_recovery(row.upcast_ref())),
            ),
            // Replacing a backup loses messages, so Settings explains it first.
            RecoveryAffordance::Reset => {
                let copy = crate::security::setup_copy(affordance);
                task_row(&copy.button, &copy.body, |row| {
                    crate::logging::warn_err(
                        "app.security action not found",
                        row.activate_action("app.security", None),
                    );
                })
            }
            RecoveryAffordance::Checking => adw::ActionRow::builder()
                .title(gettext("Recovery"))
                .subtitle(crate::matrix::recovery_subtitle(
                    crate::matrix::RecoveryStatus::Unknown,
                ))
                .build(),
        }
    }

    fn turn_on_recovery(&self, control: &gtk::Widget) {
        if let Some(client) = self.client() {
            crate::security::turn_on_recovery(control, client);
        }
    }

    pub(super) fn mark_recovery_offered(&self) {
        let user_id = self.imp().user_id.borrow().clone();
        let mut offered = crate::settings::RECOVERY_OFFERED.get();
        if !user_id.is_empty() && !offered.contains(&user_id) {
            offered.push(user_id);
            crate::settings::RECOVERY_OFFERED.set(&offered);
        }
    }
}

fn centered(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(
            classes
                .iter()
                .copied()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
        .build()
}
