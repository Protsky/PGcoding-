def main():
    n = 2000000
    prime = []
    i = 0
    while i <= n:
        prime.append(i >= 2)
        i = i + 1
    p = 2
    while p * p <= n:
        if prime[p]:
            m = p * p
            while m <= n:
                prime[m] = False
                m = m + p
        p = p + 1
    count = 0
    i = 0
    while i <= n:
        if prime[i]:
            count = count + 1
        i = i + 1
    print(count)

main()
