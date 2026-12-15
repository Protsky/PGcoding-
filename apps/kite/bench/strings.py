def main():
    s = ""
    i = 0
    while i < 100000:
        s = s + str(i % 10)
        i = i + 1
    print(len(s))
    words = []
    i = 0
    while i < 100000:
        words.append("w" + str(i))
        i = i + 1
    less = 0
    i = 1
    while i < len(words):
        if words[i - 1] < words[i]:
            less = less + 1
        i = i + 1
    print(less)

main()
