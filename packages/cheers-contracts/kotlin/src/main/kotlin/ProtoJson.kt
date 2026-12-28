package com.cheers.contracts

import com.google.gson.JsonElement
import com.google.gson.JsonParser
import com.google.protobuf.Descriptors
import com.google.protobuf.Message
import com.google.protobuf.util.JsonFormat

/** JsonFormat coerces numeric JSON values into string fields. Reject that
 * coercion at the transport boundary to match the other Cheers codecs. */
object ProtoJson {
    fun parse(json: String, builder: Message.Builder): Message {
        val value = JsonParser.parseString(json)
        checkMessage(value, builder.descriptorForType, 0)
        JsonFormat.parser().merge(value.toString(), builder)
        return builder.build()
    }

    /** Responses allow additive fields; request parsing stays strict. */
    fun parseResponse(json: String, builder: Message.Builder): Message {
        val value = JsonParser.parseString(json)
        checkMessage(value, builder.descriptorForType, 0)
        JsonFormat.parser().ignoringUnknownFields().merge(value.toString(), builder)
        return builder.build()
    }

    fun print(message: Message): String = JsonFormat.printer().print(message)

    private fun checkMessage(value: JsonElement, descriptor: Descriptors.Descriptor, depth: Int) {
        require(depth <= 100) { "Message nesting exceeds 100" }
        if (value.isJsonNull) return
        // Well-known types have their own ProtoJSON representations.
        if (descriptor.fullName.startsWith("google.protobuf.")) return
        require(value.isJsonObject) { "${descriptor.fullName} must be an object" }
        for ((key, item) in value.asJsonObject.entrySet()) {
            val field = descriptor.fields.find { it.name == key || it.jsonName == key } ?: continue
            if (item.isJsonNull) continue
            if (field.isMapField) {
                require(item.isJsonObject) { "$key must be an object" }
                val valueField = field.messageType.findFieldByName("value")
                for (entry in item.asJsonObject.entrySet()) checkValue(entry.value, valueField, depth + 1)
            } else if (field.isRepeated) {
                require(item.isJsonArray) { "$key must be an array" }
                for (entry in item.asJsonArray) {
                    require(!entry.isJsonNull) { "$key cannot contain null" }
                    checkValue(entry, field, depth + 1)
                }
            } else {
                checkValue(item, field, depth + 1)
            }
        }
    }

    private fun checkValue(value: JsonElement, field: Descriptors.FieldDescriptor, depth: Int) {
        when (field.javaType) {
            Descriptors.FieldDescriptor.JavaType.STRING,
            Descriptors.FieldDescriptor.JavaType.BYTE_STRING ->
                require(value.isJsonPrimitive && value.asJsonPrimitive.isString) { "${field.name} must be a string" }
            Descriptors.FieldDescriptor.JavaType.BOOLEAN ->
                require(value.isJsonPrimitive && value.asJsonPrimitive.isBoolean) { "${field.name} must be a boolean" }
            Descriptors.FieldDescriptor.JavaType.MESSAGE -> checkMessage(value, field.messageType, depth)
            else -> Unit // JsonFormat validates numeric ranges, enums and well-known types.
        }
    }
}
