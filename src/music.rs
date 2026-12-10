use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub(crate) enum UiSound {
    UiHover,
    UiClick,
    PlainClick,
    Tap,
    SodSprout,
    SodZombie,
    Flower,
}

pub(crate) fn play_ui_sound(writer: &mut Option<MessageWriter<UiSound>>, sound: UiSound) {
    if let Some(writer) = writer {
        writer.write(sound);
    }
}
