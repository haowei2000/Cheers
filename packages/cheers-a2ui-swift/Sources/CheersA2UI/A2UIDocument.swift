import Foundation

public struct A2UIDocument: Equatable, Sendable {
    public var surfaces: [A2UISurfaceModel]

    public init(surfaces: [A2UISurfaceModel]) {
        self.surfaces = surfaces
    }
}

public struct A2UISurfaceModel: Identifiable, Equatable, Sendable {
    public let id: String
    public let rootId: String
    public let components: [String: A2UIComponent]
    public var data: [String: A2UIValue]

    public init(
        id: String,
        rootId: String,
        components: [String: A2UIComponent],
        data: [String: A2UIValue]
    ) {
        self.id = id
        self.rootId = rootId
        self.components = components
        self.data = data
    }
}

public struct A2UIComponent: Equatable, Sendable {
    public let id: String
    public let kind: Kind
    public let accessibilityLabel: String?
    public let accessibilityDescription: String?

    public enum Kind: Equatable, Sendable {
        case row(children: [String])
        case column(children: [String])
        case card(child: String?, children: [String])
        case divider
        case text(value: A2UIDynamicString)
        case textField(label: A2UIDynamicString?, placeholder: A2UIDynamicString?, path: String?, requiredMessage: String?)
        case checkBox(label: A2UIDynamicString?, path: String?)
        case button(child: String?, label: A2UIDynamicString?, action: A2UIAction?)
        case unsupported(String)
    }

    public init(
        id: String,
        kind: Kind,
        accessibilityLabel: String? = nil,
        accessibilityDescription: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.accessibilityLabel = accessibilityLabel
        self.accessibilityDescription = accessibilityDescription
    }
}

public enum A2UIDynamicString: Equatable, Sendable {
    case literal(String)
    case path(String)

    public func resolve(in data: [String: A2UIValue]) -> String {
        switch self {
        case .literal(let text):
            return text
        case .path(let pointer):
            guard let value = A2UIPath.read(pointer, from: .object(data)) else { return "" }
            switch value {
            case .string(let str): return str
            case .number(let num): return num.truncatingRemainder(dividingBy: 1) == 0 ? String(Int(num)) : String(num)
            case .bool(let flag): return flag ? "true" : "false"
            case .null, .array, .object: return ""
            }
        }
    }
}

public struct A2UIAction: Equatable, Sendable {
    public let name: String
    public let context: [String: A2UIValue]

    public init(name: String, context: [String: A2UIValue]) {
        self.name = name
        self.context = context
    }
}

public enum A2UIPath {
    public static func segments(_ path: String) -> [String]? {
        if path == "/" || path.isEmpty { return [] }
        guard path.hasPrefix("/"), path.count <= 1024 else { return nil }
        let parts = path.dropFirst().split(separator: "/", omittingEmptySubsequences: false).map { part in
            String(part).replacingOccurrences(of: "~1", with: "/").replacingOccurrences(of: "~0", with: "~")
        }
        guard parts.count <= 32 else { return nil }
        let forbidden: Set<String> = ["__proto__", "prototype", "constructor"]
        guard parts.allSatisfy({ !forbidden.contains($0) }) else { return nil }
        return parts
    }

    public static func read(_ path: String, from root: A2UIValue) -> A2UIValue? {
        guard let parts = segments(path) else { return nil }
        var current = root
        for part in parts {
            switch current {
            case .object(let dict):
                guard let next = dict[part] else { return nil }
                current = next
            case .array(let list):
                guard let index = Int(part), index >= 0, index < list.count else { return nil }
                current = list[index]
            default:
                return nil
            }
        }
        return current
    }

    public static func write(_ value: A2UIValue, to path: String, in root: [String: A2UIValue]) -> [String: A2UIValue] {
        guard let parts = segments(path), !parts.isEmpty else {
            if case .object(let dict) = value { return dict }
            return root
        }
        func set(_ current: A2UIValue, at index: Int) -> A2UIValue {
            if index == parts.count { return value }
            let key = parts[index]
            var dict = current.objectValue ?? [:]
            let child = dict[key] ?? .object([:])
            dict[key] = set(child, at: index + 1)
            return .object(dict)
        }
        return set(.object(root), at: 0).objectValue ?? root
    }

    public static func resolveContext(_ value: A2UIValue, in data: [String: A2UIValue]) -> A2UIValue {
        switch value {
        case .array(let items):
            return .array(items.map { resolveContext($0, in: data) })
        case .object(let dict):
            if let path = dict["@path"]?.stringValue ?? dict["path"]?.stringValue {
                return read(path, from: .object(data)) ?? .null
            }
            return .object(dict.mapValues { resolveContext($0, in: data) })
        default:
            return value
        }
    }
}

public enum A2UIParserError: LocalizedError, Equatable {
    case invalidDocument(String)

    public var errorDescription: String? {
        switch self {
        case .invalidDocument(let reason): return reason
        }
    }
}

public extension A2UIDocument {
    static func parse(data jsonData: Data) throws -> A2UIDocument {
        let root = try JSONDecoder().decode(A2UIValue.self, from: jsonData)
        return try parse(root)
    }

    static func parse(_ root: A2UIValue) throws -> A2UIDocument {
        guard let messages = root["messages"]?.arrayValue, !messages.isEmpty else {
            throw A2UIParserError.invalidDocument("A2UI document is missing messages.")
        }

        var surfaceOrder: [String] = []
        var surfaceComponents: [String: [String: A2UIComponent]] = [:]
        var surfaceRoots: [String: String] = [:]
        var surfaceData: [String: [String: A2UIValue]] = [:]

        for message in messages {
            if let create = message["createSurface"]?.objectValue {
                let id = create["surfaceId"]?.stringValue ?? "main"
                if !surfaceOrder.contains(id) { surfaceOrder.append(id) }
                if let list = create["components"]?.arrayValue {
                    let parsed = parseComponents(list)
                    surfaceComponents[id, default: [:]].merge(parsed) { _, new in new }
                    if surfaceRoots[id] == nil {
                        surfaceRoots[id] = parsed["root"] != nil ? "root" : list.first?["id"]?.stringValue
                    }
                }
                if let dataObj = create["dataModel"]?.objectValue {
                    surfaceData[id] = dataObj
                }
            }

            if let update = message["updateComponents"]?.objectValue ?? message["surfaceUpdate"]?.objectValue {
                let id = update["surfaceId"]?.stringValue ?? surfaceOrder.first ?? "main"
                if !surfaceOrder.contains(id) { surfaceOrder.append(id) }
                if let list = update["components"]?.arrayValue {
                    let parsed = parseComponents(list)
                    surfaceComponents[id, default: [:]].merge(parsed) { _, new in new }
                    if surfaceRoots[id] == nil {
                        surfaceRoots[id] = parsed["root"] != nil ? "root" : list.first?["id"]?.stringValue
                    }
                }
            }

            if let begin = message["beginRendering"]?.objectValue {
                let id = begin["surfaceId"]?.stringValue ?? surfaceOrder.first ?? "main"
                if !surfaceOrder.contains(id) { surfaceOrder.append(id) }
                if let rootId = begin["root"]?.stringValue {
                    surfaceRoots[id] = rootId
                }
            }

            if let dataUpdate = message["updateDataModel"]?.objectValue ?? message["dataModelUpdate"]?.objectValue {
                let id = dataUpdate["surfaceId"]?.stringValue ?? surfaceOrder.first ?? "main"
                if !surfaceOrder.contains(id) { surfaceOrder.append(id) }
                let path = dataUpdate["path"]?.stringValue ?? "/"
                if let value = dataUpdate["value"] {
                    surfaceData[id] = A2UIPath.write(value, to: path, in: surfaceData[id] ?? [:])
                } else if let contents = dataUpdate["contents"]?.objectValue {
                    surfaceData[id] = A2UIPath.write(.object(contents), to: path, in: surfaceData[id] ?? [:])
                }
            }
        }

        let surfaces = surfaceOrder.compactMap { id -> A2UISurfaceModel? in
            guard let components = surfaceComponents[id], !components.isEmpty else { return nil }
            let rootId = surfaceRoots[id] ?? (components["root"] != nil ? "root" : components.keys.sorted().first ?? "root")
            return A2UISurfaceModel(
                id: id,
                rootId: rootId,
                components: components,
                data: surfaceData[id] ?? [:]
            )
        }
        guard !surfaces.isEmpty else {
            throw A2UIParserError.invalidDocument("No renderable A2UI surfaces found.")
        }
        return A2UIDocument(surfaces: surfaces)
    }

    private static func parseComponents(_ list: [A2UIValue]) -> [String: A2UIComponent] {
        var map: [String: A2UIComponent] = [:]
        for item in list {
            guard let obj = item.objectValue,
                  let id = obj["id"]?.stringValue,
                  let type = obj["component"]?.stringValue else { continue }
            let a11y = obj["@accessibility"]?.objectValue
            let label = a11y?["label"]?.stringValue
            let desc = a11y?["description"]?.stringValue

            let kind: A2UIComponent.Kind
            switch type {
            case "Row":
                let children = obj["children"]?.arrayValue?.compactMap(\.stringValue) ?? []
                kind = .row(children: children)
            case "Column":
                let children = obj["children"]?.arrayValue?.compactMap(\.stringValue) ?? []
                kind = .column(children: children)
            case "Card":
                let child = obj["child"]?.stringValue
                let children = obj["children"]?.arrayValue?.compactMap(\.stringValue) ?? []
                kind = .card(child: child, children: children)
            case "Divider":
                kind = .divider
            case "Text":
                kind = .text(value: dynamicString(obj["text"]) ?? .literal(""))
            case "TextField":
                kind = .textField(
                    label: dynamicString(obj["label"]),
                    placeholder: dynamicString(obj["placeholder"]),
                    path: pathBinding(obj["value"]),
                    requiredMessage: requiredCheckMessage(obj["@checks"])
                )
            case "CheckBox":
                kind = .checkBox(
                    label: dynamicString(obj["label"]),
                    path: pathBinding(obj["value"])
                )
            case "Button":
                kind = .button(
                    child: obj["child"]?.stringValue,
                    label: dynamicString(obj["label"]) ?? dynamicString(obj["text"]),
                    action: parseAction(obj["action"])
                )
            default:
                kind = .unsupported(type)
            }

            map[id] = A2UIComponent(
                id: id,
                kind: kind,
                accessibilityLabel: label,
                accessibilityDescription: desc
            )
        }
        return map
    }

    private static func dynamicString(_ value: A2UIValue?) -> A2UIDynamicString? {
        guard let value else { return nil }
        if let str = value.stringValue { return .literal(str) }
        if let path = pathBinding(value) { return .path(path) }
        return nil
    }

    private static func pathBinding(_ value: A2UIValue?) -> String? {
        guard let obj = value?.objectValue else { return nil }
        return obj["@path"]?.stringValue ?? obj["path"]?.stringValue
    }

    private static func requiredCheckMessage(_ value: A2UIValue?) -> String? {
        guard let checks = value?.arrayValue else { return nil }
        for check in checks {
            if check["condition"]?["@call"]?.stringValue == "required" {
                return check["message"]?.stringValue ?? "Required"
            }
        }
        return nil
    }

    private static func parseAction(_ value: A2UIValue?) -> A2UIAction? {
        guard let obj = value?.objectValue else { return nil }
        let event = obj["event"]?.objectValue ?? obj
        guard let name = event["name"]?.stringValue else { return nil }
        return A2UIAction(name: name, context: event["context"]?.objectValue ?? [:])
    }
}
