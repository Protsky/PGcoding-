; a loop written as tail recursion must run in constant space
(define (loop i acc) (if (= i 0) acc (loop (- i 1) (+ acc i))))
(display (loop 1000000 0)) (newline)
; mutual tail recursion
(define (even? n) (if (= n 0) #t (odd? (- n 1))))
(define (odd? n) (if (= n 0) #f (even? (- n 1))))
(display (even? 100001)) (newline)
; a closure captured inside a loop keeps its frame alive
(define (adders n acc) (if (= n 0) acc (adders (- n 1) (cons (lambda (x) (+ x n)) acc))))
(define fs (adders 5 '()))
(display (map (lambda (f) (f 100)) fs)) (newline)
