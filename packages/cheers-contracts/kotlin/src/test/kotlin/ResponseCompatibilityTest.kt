import com.cheers.contracts.ProtoJson
import com.cheers.contracts.chat.v2.ErrorEnvelope
import org.junit.Assert.*
import org.junit.Test

class ResponseCompatibilityTest {
    @Test fun responseAllowsAdditiveFieldsWhileStrictParsingStillRejectsThem() {
        val raw = """{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","future_detail":true},"future_envelope":{}}"""
        val response = ProtoJson.parseResponse(raw, ErrorEnvelope.newBuilder()) as ErrorEnvelope
        assertEquals("AI_CONSENT_REQUIRED", response.error.code)
        try { ProtoJson.parse(raw, ErrorEnvelope.newBuilder()); fail("Strict parsing must reject unknown fields") }
        catch (_: com.google.protobuf.InvalidProtocolBufferException) { }
    }

    @Test fun responseNeverCoercesNumericCodesToStrings() {
        try { ProtoJson.parseResponse("""{"error":{"code":123}}""", ErrorEnvelope.newBuilder()); fail("Numeric string coercion must be rejected") }
        catch (_: IllegalArgumentException) { }
    }
}
