use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub(crate) enum UiSound {
    PlainClick,
    SodSprout,
    SodZombie,
}

pub(crate) fn play_ui_sound(writer: &mut Option<MessageWriter<UiSound>>, sound: UiSound) {
    if let Some(writer) = writer {
        writer.write(sound);
    }
}
