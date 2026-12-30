package main

// One program, four modes: hello | int | float | string.

import (
	"fmt"
	"os"
	"strings"
)

func intLoop() int64 {
	var acc int64 = 0
	for i := int64(0); i < 50000000; i++ {
		acc = (acc*31 + i) % 1000000007
	}
	return acc
}

func floatLoop() int64 {
	sum := 0.0
	for i := int64(0); i < 100000000; i++ {
		denom := float64(2*i + 1)
		if i%2 == 0 {
			sum += 1.0 / denom
		} else {
			sum -= 1.0 / denom
		}
	}
	return int64(sum * 1000000.0)
}

func stringScan() int64 {
	pattern := "the quick brown fox jumps over the lazy dog. "
	text := strings.Repeat(pattern, 23302)
	var count int64 = 0
	for pass := 0; pass < 50; pass++ {
		for i := 0; i < len(text); i++ {
			if text[i] == 'e' {
				count++
			}
		}
	}
	return count
}

func main() {
	mode := "hello"
	if len(os.Args) > 1 {
		mode = os.Args[1]
	}
	switch mode {
	case "int":
		fmt.Println(intLoop())
	case "float":
		fmt.Println(floatLoop())
	case "string":
		fmt.Println(stringScan())
	default:
		fmt.Println("hello")
	}
}
