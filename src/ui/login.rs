use crate::auth::{Auth, Phase};
use opentui::prelude::*;

pub fn draw(app: &App, panel: &View, auth: &Auth) {
    let theme = app.theme();
    let (width, height) = app.size();
    panel
        .clear()
        .column()
        .gap(0)
        .padding_x(0)
        .justify(Justify::Center)
        .align_items(Align::Center);

    if let Phase::Scan(code) = &auth.phase {
        let side_by_side = width >= code.width + 32;
        let needed_height = code.height + u16::from(!side_by_side);
        if width < code.width || height < needed_height {
            panel.add(
                &Text::new(
                    app,
                    format!(
                        "Amplía la terminal a {} × {} para ver el QR completo.",
                        code.width,
                        code.height + 1
                    ),
                )
                .bold(),
            );
            return;
        }
        let qr = View::new(app)
            .size(code.width, code.height)
            .shrink(0.0)
            .bg(Color::WHITE);
        qr.add(
            &Text::new(app, code.cells.as_str())
                .size(code.width, code.height)
                .wrap(WrapMode::None)
                .fg(Color::BLACK)
                .bg(Color::WHITE)
                .selectable(false),
        );
        if side_by_side {
            let steps = View::new(app).width(29).shrink(0.0).gap(1);
            steps.add(&Text::new(app, "Vincula Telegram").fg(theme.accent).bold());
            steps.add(&Text::new(
                app,
                "En tu móvil, abre Telegram:\nAjustes → Dispositivos →\nVincular dispositivo.",
            ));
            steps.add(
                &Text::new(
                    app,
                    "Apunta la cámara a este QR. Se renueva automáticamente.",
                )
                .fg(theme.muted),
            );
            steps.add(&Text::new(app, "Esc  Salir").fg(theme.muted));
            panel.row().gap(2).add(&qr).add(&steps);
        } else {
            panel.add(
                &Text::new(app, "Telegram › Ajustes › Dispositivos")
                    .height(1)
                    .truncate(true),
            );
            panel.add(&qr);
        }
        return;
    }

    let card = View::new(app)
        .width(width.saturating_sub(4).clamp(1, 55))
        .gap(1);
    let password = matches!(auth.phase, Phase::Password { .. });
    card.add(
        &Text::new(
            app,
            if password {
                "Verificación en dos pasos"
            } else {
                "Malaak · Vincular Telegram"
            },
        )
        .fg(theme.accent)
        .bold(),
    );
    card.add(&Text::new(app, auth.note.as_str()));
    if password {
        let masked = if auth.secret.is_empty() {
            "Contraseña".into()
        } else {
            "•".repeat(auth.secret.chars().count().min(32))
        };
        card.add(
            &Text::new(app, masked)
                .bg(theme.input_focused_bg)
                .selectable(false),
        );
        card.add(&Text::new(app, "Enter  Verificar    Esc  Salir").fg(theme.muted));
    } else {
        card.add(&Text::new(app, "Esc  Salir").fg(theme.muted));
    }
    panel.add(&card);
}
