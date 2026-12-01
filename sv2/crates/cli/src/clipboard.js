// The host user's clipboard, for `sv2 clipboard` (clipboard.rs). Run by
// /usr/bin/osascript -l JavaScript, as the host user, never in a sandbox.
//
//   read [NAME]   the text on the pasteboard, to standard output, as UTF-8
//   read-concealed [NAME]
//                 the same, and an item marked concealed too (--force)
//   write [NAME]  standard input, UTF-8, onto the pasteboard as text
//
// NAME: a pasteboard of that name in place of the general one, which is the
// user's clipboard. For tests, which must not change it.
//
// Exit status, one meaning each:
//   0  done
//   3  read: the item is marked concealed (a password manager's)
//   4  read, read-concealed: the pasteboard has no text
//   5  read-concealed: done, and the item was marked concealed
//   1  anything else, said on standard error
ObjC.import("AppKit");
ObjC.import("stdlib");

function run(argv) {
    var pb = argv.length > 1
        ? $.NSPasteboard.pasteboardWithName(argv[1])
        : $.NSPasteboard.generalPasteboard;
    if (!pb || pb.isNil()) {
        throw new Error("cannot reach the pasteboard");
    }
    var TEXT = "public.utf8-plain-text";
    var s;
    var concealed = false;
    if (argv[0] === "read" || argv[0] === "read-concealed") {
        var types = pb.types;
        if (!types || types.isNil()) {
            throw new Error("cannot read the pasteboard");
        }
        // nspasteboard.org: what password managers mark a secret with.
        concealed = ObjC.deepUnwrap(types).indexOf("org.nspasteboard.ConcealedType") >= 0;
        if (concealed && argv[0] === "read") {
            $.exit(3);
        }
        s = pb.stringForType(TEXT);
        if (!s || s.isNil() || ObjC.unwrap(s) === "") {
            $.exit(4);
        }
        $.NSFileHandle.fileHandleWithStandardOutput.writeData(
            s.dataUsingEncoding($.NSUTF8StringEncoding));
        if (concealed) {
            $.exit(5);
        }
    } else if (argv[0] === "write") {
        var data = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile;
        s = $.NSString.alloc.initWithDataEncoding(data, $.NSUTF8StringEncoding);
        if (!s || s.isNil()) {
            throw new Error("the text is not UTF-8");
        }
        pb.clearContents;
        if (!pb.setStringForType(s, TEXT)) {
            throw new Error("the pasteboard did not take the text");
        }
    } else {
        throw new Error("usage: read|read-concealed|write [NAME]");
    }
    // Nothing more on standard output: osascript prints a value returned.
    return undefined;
}
