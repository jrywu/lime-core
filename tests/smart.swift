// Run with the test database path from the macOS workflow.
func withText<T>(_ string: String, _ body: (LimeDeskText) -> T) -> T {
    Array(string.utf16).withUnsafeBufferPointer {
        body(LimeDeskText(data: $0.baseAddress, size: $0.count))
    }
}

func typeWord(_ path: String) -> String {
    let model = withText(path) { lime_model_open($0, LimeDeskText(), 1, 0) }!
    defer { lime_model_close(model) }
    let graph = lime_graph_new()!
    defer { lime_graph_free(graph) }
    var source = LimeDeskSource()
    source.model = model
    var state = LimeDeskState()
    var selected = UInt32.max
    var word = ""
    withText("a") { key in
        let status = withUnsafeMutablePointer(to: &word) { output in
            lime_model_array_rows(model, 0, 0, key, { context, row in
                let value = row!.pointee.word
                let units = UnsafeBufferPointer(start: value.data, count: value.size)
                context!.assumingMemoryBound(to: String.self).pointee = String(decoding: units, as: UTF16.self)
                return 0
            }, output)
        }
        precondition(status == 1 && !word.isEmpty)
        withText(word) { candidate in
            withUnsafePointer(to: candidate) { words in
                var input = LimeDeskInput()
                input.words = words
                input.count = 1
                input.key = key
                input.value = candidate
                withUnsafePointer(to: input) { data in
                    let buffer = LimeDeskBuffer(data: data, count: 1, before: LimeDeskText(), cursor: 0, phonetic: 4)
                    precondition(lime_session_recalculate(graph, source, buffer, &state) == 1)
                }
            }
        }
    }
    precondition(lime_graph_apply(graph, &selected, { context, position, choice, _ in
        precondition(position == 0)
        context!.assumingMemoryBound(to: UInt32.self).pointee = choice
    }) == 1)
    precondition(selected == 0)
    let id = lime_session_begin()
    var pending = id
    precondition(lime_session_finish(&pending, id, 1) == 1)
    return word
}

print(typeWord(CommandLine.arguments[1]))
