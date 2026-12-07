//! A relay can publish a wallet, a subscription window, an unqueryable result or an error.
use super::{
    account_logo, egui, quota, reset_text, theme, Account, Card, Color32, Provider, RelayIcon,
    Snapshot, H, W,
};

struct Reading {
    title: String,
    value: String,
    annotation: String,
    exhausted: bool,
}
fn reading(snapshot: &Snapshot, provider: Provider) -> Option<Reading> {
    use quota::relay::Scope;
    let relay = snapshot.relay.as_ref()?;
    let Some(metric) = relay.primary() else {
        return Some(Reading {
            title: crate::tr!("账户余额与套餐额度", "Balance and plan quota").into(),
            value: relay.unavailable_text().into(),
            annotation: if provider == Provider::NewApi {
                crate::tr!(
                    "请检查查询模板或账户查询权限",
                    "Check your query template or account permissions"
                )
            } else {
                crate::tr!(
                    "请到站点查看账户余额或套餐",
                    "See the site for balance or plan details"
                )
            }
            .into(),
            exhausted: false,
        });
    };
    let label = quota::display_label(&metric.label);
    let title = match (metric.scope, &*label) {
        (Scope::Account, _) if metric.label == "账户余额" => {
            crate::tr!("账户余额", "Account balance").into()
        }
        (Scope::Account, _) => crate::tr!("账户剩余额度", "Remaining account quota").into(),
        _ if metric.label == "剩余额度" => label.to_string(),
        _ => crate::tr!("{}剩余","{} remaining";label),
    };
    let exhausted = !metric.unlimited && metric.remaining.is_some_and(|n| n <= 0.);
    let annotation = match (exhausted, metric.scope) {
        (true, _) => crate::tr!("{}已用尽","{} exhausted";label),
        (_, Scope::Subscription) => {
            let resets = snapshot
                .windows
                .iter()
                .chain(&snapshot.extra)
                .find(|w| w.label == metric.label)
                .and_then(|w| w.reset);
            format!(
                "{} · {}",
                relay.source,
                reset_text(resets, &chrono::Local::now())
            )
        }
        _ => crate::tr!("{} · 以站点返回单位为准","{} · Units reported by the site";relay.source),
    };
    Some(Reading {
        title,
        value: metric.remaining_text(),
        annotation,
        exhausted,
    })
}
pub(super) fn draw(
    card: &Card,
    account: &Account,
    icon: RelayIcon,
    state: Option<&Result<Snapshot, String>>,
) -> bool {
    account_logo(card, account.provider, icon, 85., 105., 44.);
    let data = state
        .and_then(|r| r.as_ref().ok())
        .and_then(|s| reading(s, account.provider));
    let Some(reading) = data else {
        let hint = state
            .and_then(|r| r.as_ref().err())
            .map(String::as_str)
            .unwrap_or(crate::tr!("等待更新额度", "Waiting for quota"));
        for (line, msg) in card
            .wrap(hint, 11., W::Regular, 226., 3)
            .into_iter()
            .enumerate()
        {
            card.text(
                125.,
                99. + 17. * line as f32,
                &msg,
                11.,
                W::Regular,
                theme::GRAY,
                H::Left,
            );
        }
        return false;
    };
    let warning = Color32::from_rgb(255, 166, 77);
    let number_size =
        (23. * 225. / card.text_w(&reading.value, 23., W::Semibold).max(225.)).clamp(12., 23.);
    let text_rows = [
        (
            78.,
            11.,
            W::Semibold,
            176.,
            theme::GRAY,
            reading.title.as_str(),
        ),
        (
            109.,
            number_size,
            W::Semibold,
            225.,
            if reading.exhausted {
                warning
            } else {
                theme::WHITE
            },
            reading.value.as_str(),
        ),
        (
            132.,
            10.5,
            W::Regular,
            225.,
            if reading.exhausted {
                warning
            } else {
                theme::GRAY
            },
            reading.annotation.as_str(),
        ),
    ];
    for (baseline, size, weight, width, ink, text) in text_rows {
        card.text(
            125.,
            baseline,
            &card.fit(text, size, weight, width),
            size,
            weight,
            ink,
            H::Left,
        );
    }
    let caption = crate::tr!("明细 ›", "Details ›");
    let right = 355.;
    let width = (card.text_w(caption, 10., W::Regular) + 12.).max(47.);
    card.text(right, 77., caption, 10., W::Regular, theme::GRAY, H::Right);
    card.hit(
        right - width,
        60.,
        width + 3.,
        22.,
        ("relay-details", &account.id),
    )
    .on_hover_text(crate::tr!(
        "查看全部周期与额度",
        "View all periods and quotas"
    ))
    .clicked()
}

fn icon_image(ui: &egui::Ui, service: Provider, symbol: RelayIcon) -> Option<egui::Image<'static>> {
    let side = 18.;
    let pixels = (ui.ctx().pixels_per_point() * side).round().max(1.) as u32;
    let texture = super::relay_logo_texture(ui.ctx(), service, symbol, pixels)?;
    let image = egui::Image::from_texture((texture.id(), egui::Vec2::splat(side)));
    Some(if symbol == RelayIcon::Key {
        image.tint(ui.visuals().text_color())
    } else {
        image
    })
}
pub(super) fn icon_picker(ui: &mut egui::Ui, account: &Account, selected: &mut RelayIcon) {
    ui.horizontal(|ui| {
        let caption = ui.label(crate::tr!("图标", "Icon"));
        if let Some(preview) = icon_image(ui, account.provider, *selected) {
            ui.add(preview);
        }
        let combo = egui::ComboBox::from_id_salt(("relay-appearance", &account.id))
            .selected_text(selected.label())
            .width(124.);
        let response = combo.show_ui(ui, |ui| {
            for symbol in RelayIcon::ALL {
                let button = match icon_image(ui, account.provider, symbol) {
                    None => egui::Button::new(symbol.label()),
                    Some(image) => egui::Button::image_and_text(image, symbol.label()),
                }
                .selected(*selected == symbol);
                if ui.add_sized([ui.available_width(), 26.], button).clicked() {
                    *selected = symbol;
                    ui.close_menu();
                }
            }
        });
        response.response.labelled_by(caption.id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use quota::relay::{Amount, Quota, Scope};
    #[test]
    fn wallet_unknown_zero_and_unlimited_do_not_render_the_same_way() {
        let mut snapshot = Snapshot {
            relay: Some(Quota {
                amounts: vec![],
                expires_at: None,
                source: "Site".into(),
            }),
            ..Default::default()
        };
        let view = reading(&snapshot, Provider::NewApi).unwrap();
        assert!(!view.exhausted);
        assert!(view.value.contains("不可查询"));
        let amount = Amount {
            scope: Scope::Account,
            label: "账户余额".into(),
            remaining: Some(0.),
            used: None,
            limit: None,
            unit: "USD".into(),
            unlimited: false,
        };
        snapshot.relay.as_mut().unwrap().amounts.push(amount);
        let view = reading(&snapshot, Provider::NewApi).unwrap();
        assert!(view.exhausted);
        assert_eq!(view.value, "0 USD");
        snapshot.relay.as_mut().unwrap().amounts[0].unlimited = true;
        assert!(!reading(&snapshot, Provider::NewApi).unwrap().exhausted);
    }
}
