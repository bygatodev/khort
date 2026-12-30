package dev.bygato.khort;

import android.nfc.cardemulation.HostApduService;
import android.os.Bundle;

/** Поки відкрито екран «Отримати», інший телефон читає наш код дотиком. В усіх інших випадках мовчимо. */
public class Card extends HostApduService {
    static volatile String link;
    private final Tag4 tag = new Tag4();
    @Override public byte[] processCommandApdu(byte[] a, Bundle b) { return tag.answer(a, link); }
    @Override public void onDeactivated(int why) { tag.reset(); }
}
