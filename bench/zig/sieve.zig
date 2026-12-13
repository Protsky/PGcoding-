const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const n: usize = 20_000_000;
    const is_prime = try init.gpa.alloc(bool, n + 1);
    defer init.gpa.free(is_prime);
    @memset(is_prime, true);
    is_prime[0] = false;
    is_prime[1] = false;
    var i: usize = 2;
    while (i * i <= n) : (i += 1) {
        if (is_prime[i]) {
            var j = i * i;
            while (j <= n) : (j += i) is_prime[j] = false;
        }
    }
    var count: usize = 0;
    for (is_prime) |p| count += @intFromBool(p);
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d}\n", .{count}));
}
