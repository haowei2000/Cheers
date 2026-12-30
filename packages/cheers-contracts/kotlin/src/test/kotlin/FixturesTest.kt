import com.cheers.contracts.chat.v1.SendMessageRequest
import com.cheers.contracts.testing.v1.JsonCompatibilitySample
import com.google.gson.JsonParser
import com.cheers.contracts.ProtoJson
import org.junit.Assert.*
import org.junit.Test
import java.io.File

class FixturesTest {
    @Test fun sharedProtoJsonFixtures() {
        val cases = JsonParser.parseString(File(System.getenv("CHEERS_CONTRACT_FIXTURES")).readText()).asJsonArray
        for (element in cases) {
            val case = element.asJsonObject
            val id = case["id"].asString
            val reject = case["reject"]?.asBoolean == true
            val builder = when (case["type"].asString) {
                "send" -> SendMessageRequest.newBuilder()
                "send_v2" -> com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()
                "receipt" -> com.cheers.contracts.chat.v2.SubmissionReceipt.newBuilder()
                "error" -> com.cheers.contracts.chat.v2.ErrorEnvelope.newBuilder()
                else -> JsonCompatibilitySample.newBuilder()
            }
            try {
                ProtoJson.parse(case["input"].toString(), builder)
            } catch (error: Exception) {
                assertTrue("$id rejected valid input: $error", reject)
                continue
            }
            assertFalse("$id accepted invalid input", reject)
            val actual = JsonParser.parseString(ProtoJson.print(builder.build()))
            assertEquals(id, case["expected"], actual)
        }
    }
}
