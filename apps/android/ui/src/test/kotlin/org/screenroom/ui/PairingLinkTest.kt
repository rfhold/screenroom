package org.screenroom.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingLinkTest {
    @Test fun browserOnlyOpensTheSelectedServer() {
        val address = "https://example.test/signin"
        assertEquals("$address#pair=1234-ABCD", browserSignInLink("https://EXAMPLE.test:443", address, "1234-ABCD"))
        for (endpoint in listOf("https://other.test", "https://example.test:444", "http://example.test")) {
            assertNull(browserSignInLink(endpoint, address, "1234-ABCD"))
        }
        assertNull(browserSignInLink("https://example.test", "$address?transaction=private", "1234-ABCD"))
    }

    @Test fun acceptsSignInOriginAndHumanCodeOnly() {
        for (origin in listOf("https://screenroom.test", "https://example.test:8443",
            "http://localhost:3000", "http://127.0.0.1", "http://[::1]:3000")) {
            assertEquals("$origin/signin#pair=A2B3-C4D5", pairingLink("$origin/signin", "A2B3-C4D5"))
        }
    }

    @Test fun rejectsAmbiguousOrCredentialedLinks() {
        for (address in listOf("http://example.test/signin", "http://localhost.example.test/signin",
            "https://name@example.test/signin", "https://name:secret@example.test/signin",
            "https://example.test/signin?token=secret", "https://example.test/signin#transaction",
            "https://example.test/signin/", "https://example.test/%73ignin", "https://example.test/path/signin",
            "https://example.test:0/signin", "https://example.test:65536/signin", "https://example.test:/signin",
            "https://[::1%25local]/signin", "//example.test/signin", "file:///signin", " https://example.test/signin")) {
            assertNull(address, pairingLink(address, "1234-ABCD"))
        }
    }

    @Test fun rejectsMalformedCodesAndExtraFields() {
        for (code in listOf("ABCD1234", "1234-ABCD&token=xyz", "ABCD-EFGH", "1234-ABCD\n", "1234-ABCD#extra", "")) {
            assertNull(code, pairingLink("https://example.test/signin", code))
        }
    }
}
