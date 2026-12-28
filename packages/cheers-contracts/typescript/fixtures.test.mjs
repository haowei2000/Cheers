import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fromJson, toJson } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "../generated/typescript/cheers/chat/v1/messages_pb.js";
import { JsonCompatibilitySampleSchema } from "../generated/typescript/cheers/testing/v1/compatibility_pb.js";

import { SendMessageRequestSchema as SendV2, SubmissionReceiptSchema, ErrorEnvelopeSchema } from "../generated/typescript/cheers/chat/v2/submissions_pb.js";

const cases = JSON.parse(readFileSync(new URL("../fixtures/protojson.json", import.meta.url)));
for (const fixture of cases) {
  test(fixture.id, () => {
    const schema = ({send: SendMessageRequestSchema, sample: JsonCompatibilitySampleSchema, send_v2: SendV2, receipt: SubmissionReceiptSchema, error: ErrorEnvelopeSchema})[fixture.type];
    const parse = () => fromJson(schema, fixture.input);
    if (fixture.reject) {
      assert.throws(parse);
    } else {
      assert.deepEqual(toJson(schema, parse()), fixture.expected);
    }
  });
}
