use super::*;

impl PeopleLayer {
    pub(super) fn open_create(
        &mut self,
        moving: Vec<ardia_state::TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.host.store().snapshot();
        let p = self.look(window).p;
        let input = cx.new(|cx| {
            TextInput::new(
                if state.settings.spaces_enabled {
                    "Space name"
                } else {
                    "Profile name"
                },
                cx,
            )
        });
        input.update(cx, |input, cx| {
            input.set_style(crate::primitives::text_input::InputStyle::palette(&p), cx)
        });
        let subscription =
            cx.subscribe_in(&input, window, |layer, _, event, window, cx| match event {
                InputEvent::Submit(_) => layer.submit_create(window, cx),
                InputEvent::Cancel => layer.close(cx),
                _ => {}
            });
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        let current = state
            .window(self.window_id.as_str())
            .map(|w| w.profile_id.clone())
            .or_else(|| Some(ProfileId::from(state.settings.default_profile_id.clone())));
        self.create = Some(CreateSheet {
            input,
            form: CreateForm {
                color: unused_profile_color(&state),
                share: state.settings.spaces_enabled,
                share_with: current,
            },
            moving,
            _input: subscription,
        });
    }

    pub(crate) fn create_space(
        &mut self,
        profile: Option<ProfileId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_create(Vec::new(), window, cx);
        if let Some(sheet) = self.create.as_mut() {
            sheet.form.share_with = profile;
        }
    }
}
